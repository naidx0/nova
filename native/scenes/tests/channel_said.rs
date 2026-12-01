//! Walk r4 lane C (owner, Nov 28, 52: "No messages yet after I said hello"): a channel's sidebar line is its newest
//! message, whoever said it; a person's own words count in a channel where no Pilot answers.

#[gpui::test]
fn a_channel_row_says_the_persons_own_newest_words(cx: &mut gpui::TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("channel-said");
    let api = booted.api.clone();
    let id = api.create_thread("Launch".into(), "claude".into(), None, None, None).unwrap();
    {
        let s = nova_data::sequence_core::Store::open(booted.paths.store.join("sequence.db")).unwrap();
        s.set_thread_kind(id, "project").unwrap();
        s.add_message(id, "user", "text", "hello there").unwrap();
    }
    let model = nova_scenes::real::sidebar(&api);
    let row = model.sections.iter().flat_map(|s| s.channels.iter()).find(|c| c.key.as_ref() == nova_scenes::real::thread_key(id)).expect("the channel's row");
    assert_eq!(row.line.as_deref(), Some("hello there"), "the person's hello, not No messages yet");
}

use gpui::{px, size, TestAppContext, VisualTestContext};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn draw(vcx: &mut VisualTestContext) {
    for _ in 0..3 {
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx)
        });
        vcx.run_until_parked();
    }
    nova_kit::motion::run_out();
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    vcx.run_until_parked();
}

/// A fresh back end with one empty channel, open in Nova: (api, channel key, window).
fn empty_channel<'a>(cx: &'a mut TestAppContext, tag: &str) -> (std::sync::Arc<nova_data::Api>, String, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp(tag);
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let id = api.create_thread("launch".into(), "claude".into(), None, None, None).unwrap();
    api.store.lock().unwrap().set_thread_kind(id, "project").unwrap();
    let key = nova_scenes::real::thread_key(id).to_string();
    let route = Route::Channel(key.clone().into());
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(size(px(1280.), px(800.)));
    vcx.update(|w, _| w.activate_window());
    draw(vcx);
    (api, key, vcx)
}

/// Walk r4 (owner, Nov 28, 52: "with a small chat like that it's difficult to communicate"): an empty channel says what
/// it is and how to start, its mark, its name and one line, in the middle of the page.
#[gpui::test]
fn an_empty_channel_shows_its_mark_its_name_and_how_to_start(cx: &mut TestAppContext) {
    let (_api, _key, vcx) = empty_channel(cx, "channel-empty-state");
    let title = vcx.debug_bounds("thread-empty-title").expect("the channel's name");
    let mark = vcx.debug_bounds("channel-empty-mark").expect("the channel's mark over it");
    let hint = vcx.debug_bounds("channel-empty-hint").expect("one line on how to start");
    assert!(mark.bottom() <= title.top() && title.bottom() <= hint.top(), "mark, name, line, top to bottom: {mark:?} {title:?} {hint:?}");
    assert!((f32::from(mark.center().x) - f32::from(hint.center().x)).abs() <= 1., "centred on one axis: {mark:?} {hint:?}");
}

/// Walk r4 (owner, Nov 28, 52: "No messages yet after I said hello"): New, Channel, a hello. The channel opens with the
/// hello in it on the next frame and no empty state behind it, and its sidebar row says the hello.
#[gpui::test]
fn a_hello_that_starts_a_channel_shows_in_it_at_once(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("channel-sent-at-once");
    cx.update(|cx| {
        nova_kit::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
    vcx.simulate_resize(size(px(1280.), px(800.)));
    vcx.update(|w, _| w.activate_window());
    draw(vcx);
    vcx.update(|_, cx| nova_scenes::chat::thread("new", cx).update(cx, |v, cx| {
        v.new_kind = nova_scenes::chat::add::NewKind::Channel;
        v.composer.update(cx, |c, cx| {
            c.set_text("hello there", cx);
            c.send(cx);
        })
    }));
    vcx.run_until_parked();
    let Route::Channel(key) = vcx.update(|_, cx| nova.read(cx).route.clone()) else { panic!("the channel opens") };
    vcx.update(|w, cx| w.draw(cx).clear(cx));
    assert!(vcx.debug_bounds("msg-text-0").is_some(), "the hello is in the channel");
    assert!(vcx.debug_bounds("thread-empty-title").is_none() && vcx.debug_bounds("channel-empty-hint").is_none(), "no empty state behind it");
    let model = nova_scenes::real::sidebar(&api);
    let row = model.sections.iter().flat_map(|s| s.channels.iter()).find(|c| c.key.as_ref() == key.as_ref()).expect("the channel's row");
    assert_eq!(row.line.as_deref(), Some("hello there"), "and its sidebar row says it, not No messages yet");
}
