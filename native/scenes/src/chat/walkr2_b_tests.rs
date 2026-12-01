//! Round 2 after Max's Nov 28 walk, lane B: each test fails on 989dcd806.
#![cfg(test)]
use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_kit::icons::Mark;

use super::data::{self, ChatSource, Item, Who};
use super::view::ThreadView;

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
}

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }
}

fn open<'a>(cx: &'a mut TestAppContext, key: &str) -> (Entity<ThreadView>, &'a mut VisualTestContext) {
    init(cx);
    let key = key.to_string();
    let (view, cx) = cx.add_window_view(move |_, cx| ThreadView::new(data::Fixtures.thread(&key), cx));
    // Panes slide in over time this test does not advance.
    cx.update(|_, cx| cx.set_reduce_motion(true));
    (view, cx)
}

/// A Pilot's post far taller than the window (shot 06: the report with its list of files and checks).
fn long_post() -> Item {
    let words: Vec<String> = (0..40).map(|n| format!("Paragraph {n} of the report, long enough to wrap in the side panel at its width.")).collect();
    Item::message(Who::Pilot(Mark::Lead), "5:48 PM", vec![data::t(&words.join("\n\n"))])
}

/// B1 (06.png: "I can't type in there, can't interact with it, I can't even scroll"): a thread opened from a post taller
/// than the window drew the post at its full height and pushed the thread's replies and chat box out of the panel. The
/// replies and the chat box keep their room; the post scrolls in what is left.
#[gpui::test]
fn b1_a_tall_post_leaves_the_thread_its_chat_box(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "site-launch");
    cx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(900.)));
    view.update(cx, |v, _| v.set_items(vec![long_post()]));
    frames(cx);
    cx.update(|w, cx| view.update(cx, |v, cx| v.open_thread_panel(0, None, w, cx)));
    frames(cx);
    let panel = cx.debug_bounds("thread-panel").expect("the thread panel");
    let replies = cx.debug_bounds("thread-panel-replies").expect("the thread's replies and chat box");
    // Contract change: a fresh thread's place is its chat box's band, no fixed 240 px over it; the whole box is drawn
    // inside it, under the post.
    let boxed = cx.debug_bounds("composer-reply:site-launch/0-box").expect("the thread's chat box");
    assert!(boxed.top() >= replies.top() && boxed.bottom() <= replies.bottom() + gpui::px(1.), "the thread keeps room for its whole chat box: {boxed:?} in {replies:?}");
    assert!(replies.bottom() <= panel.bottom() + gpui::px(1.), "the chat box is inside the panel: {replies:?} in {panel:?}");
    let parent = cx.debug_bounds("thread-panel-parent").expect("the post on top");
    assert!(parent.bottom() <= replies.top() + gpui::px(1.), "the post stops above the thread: {parent:?} {replies:?}");
    // The post scrolls: a wheel over it moves its words up.
    let first = |cx: &mut VisualTestContext| cx.debug_bounds("thread-panel-parent-item").expect("the post").top();
    let before = first(cx);
    cx.simulate_event(gpui::ScrollWheelEvent {
        position: parent.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-300.))),
        ..Default::default()
    });
    frames(cx);
    assert!(first(cx) < before, "the post scrolls under the wheel");
}

/// B1 ("can't even copy anything"): the post on top shared its selectable runs' keys with the same post in the
/// conversation, so a press in the panel selected and the conversation's copy cleared it at once. A drag across the
/// panel's post selects its words.
#[gpui::test]
fn b1_words_in_the_thread_panel_select(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "site-launch");
    cx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(900.)));
    let post = Item::message(Who::Pilot(Mark::Lead), "5:48 PM", vec![data::t("I'll take this to be the harbor repo, since it's the one I checked first.")]);
    view.update(cx, |v, _| v.set_items(vec![post]));
    frames(cx);
    cx.update(|w, cx| view.update(cx, |v, cx| v.open_thread_panel(0, None, w, cx)));
    frames(cx);
    cx.update(|_, cx| nova_kit::selectable::forget_painted(cx));
    frames(cx);
    let panel = cx.debug_bounds("thread-panel").expect("the thread panel");
    let painted = cx.update(|_, cx| nova_kit::selectable::painted(cx));
    let (key, run) = painted.iter().find(|(_, b)| panel.contains(&b.center())).cloned().expect("the panel's post is a selectable run");
    let y = run.top() + gpui::px(8.);
    let (from, to) = (gpui::point(run.left() + gpui::px(1.), y), gpui::point(run.left() + gpui::px(80.), y));
    cx.simulate_mouse_down(from, gpui::MouseButton::Left, gpui::Modifiers::none());
    frames(cx);
    for i in 1..=4 {
        let x = from.x + (to.x - from.x) * (i as f32 / 4.);
        cx.simulate_mouse_move(gpui::point(x, y), Some(gpui::MouseButton::Left), gpui::Modifiers::none());
        frames(cx);
    }
    cx.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::none());
    frames(cx);
    let picked = cx.update(|_, cx| nova_kit::selectable::selected_text(cx));
    assert!(picked.as_deref().is_some_and(|p| p.trim_start().starts_with("I'll")), "the drag in the panel selected its words: {picked:?} ({key})");
    let outside = cx.update(|_, cx| nova_kit::selectable::painted(cx)).into_iter().filter(|(k, b)| *k == key && !panel.contains(&b.center())).count();
    assert_eq!(outside, 0, "no run outside the panel shares the panel's key {key}");
}


/// B2 (01.png): a page the turn published before its words were stored drew as a post of its own ("tm:lead" and the
/// page's chip) over the reply, and the reply's words named the page again as a second chip, `memory-and-dreaming.html`.
/// One chip per page, under the reply's words.
#[test]
fn b2_a_page_published_before_the_words_is_one_chip_under_them() {
    let mut b = super::real::Builder::new(false, Mark::Lead);
    let mut items = vec![Item::message(Who::me(), "5:40 PM", vec![data::t("tell me about this blog")])];
    let page = serde_json::json!({ "type": "artifact", "key": "/w/memory-and-dreaming.html", "title": "memory-and-dreaming", "path": "/w/memory-and-dreaming.html", "kind": "html" });
    b.event(&mut items, &page, 1_000);
    b.speak_as(Mark::Scout);
    let words = serde_json::json!({ "type": "text", "delta": "The only file I wrote is `memory-and-dreaming.html`." });
    b.event(&mut items, &words, 2_000);
    super::real::fold_work(&mut items);
    let posts: Vec<&Item> = items.iter().filter(|i| matches!(i, Item::Message { who: Who::Pilot(_), .. })).collect();
    assert_eq!(posts.len(), 1, "one post, the reply: {items:?}");
    let Item::Message { body, products, .. } = posts[0] else { unreachable!() };
    assert_eq!(products.len(), 1, "the page is the reply's product");
    let said: String = body.iter().map(|s| match s { data::Span::Text(t) => t.to_string(), _ => String::new() }).collect();
    let refs = super::products::refs_not_made(&super::markdown::doc(&said), &super::products::made_names(products));
    assert!(refs.is_empty(), "the words draw no second chip: {refs:?}");
}

/// B3 (07.png): a channel named longer than Details is wide ("Harbor one-page brief") drew its name pill wider
/// than the pane, cut at both edges. The pill stays inside the pane's padding and the name ends in an ellipsis.
#[gpui::test]
fn b3_a_long_channel_name_stays_inside_details(cx: &mut TestAppContext) {
    for key in ["site-launch", "dm:Lead"] {
        let (view, cx) = open(cx, key);
        cx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(900.)));
        view.update(cx, |v, cx| {
            v.model.name = "Harbor one-page brief for the whole team to read this week".into();
            v.toggle_details(cx);
        });
        frames(cx);
        let pane = cx.debug_bounds("details-pane").unwrap_or_else(|| panic!("{key}: Details"));
        let name = cx.debug_bounds("details-room-name").or_else(|| cx.debug_bounds("details-name")).unwrap_or_else(|| panic!("{key}: the name"));
        assert!(name.left() >= pane.left() && name.right() <= pane.right(), "{key}: the name {name:?} is inside Details {pane:?}");
    }
}

/// B4 (02.png): a Pilot DM with Details open ran its reply column into the pane and cut Details at the window's right
/// edge. At every window width the chat and Details both fit, side by side.
#[gpui::test]
fn b4_a_pilot_dm_and_details_both_fit(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "dm:Lead");
    view.update(cx, |v, cx| v.toggle_details(cx));
    for w in [900., 1100., 1300., 1600.] {
        cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(900.)));
        frames(cx);
        let pane = cx.debug_bounds("details-pane").unwrap_or_else(|| panic!("{w}: Details"));
        let rows = cx.debug_bounds("thread-rows").unwrap_or_else(|| panic!("{w}: the rows"));
        assert!(pane.right() <= gpui::px(w) + gpui::px(0.5), "{w}: Details {pane:?} inside the window");
        assert!(rows.left() >= gpui::px(0.) && rows.right() <= pane.left() + gpui::px(0.5), "{w}: the rows {rows:?} beside Details {pane:?}");
    }
}

/// B4 (02.png): the "Scroll to end" pill sat on the reply's words. Words fade out under the pill: the bottom fade
/// reaches over the pill's top.
#[gpui::test]
fn b4_scroll_to_end_sits_clear_of_the_words(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "dm:Lead");
    cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(700.)));
    let long: Vec<String> = (0..30).map(|n| format!("Line {n} of a long answer about memory and dreaming.")).collect();
    view.update(cx, |v, _| {
        v.set_items(vec![Item::bubble("tell me about this blog"), Item::message(Who::Pilot(Mark::Lead), "5:48 PM", vec![data::t(&long.join("\n\n"))])]);
        v.forced.scroll_end = true;
    });
    frames(cx);
    let pill = cx.debug_bounds("scroll-to-end-pill").expect("the pill");
    let fade = cx.debug_bounds("chat-bottom-fade").expect("the bottom fade");
    assert!(fade.top() <= pill.top() && fade.bottom() >= pill.bottom(), "the fade {fade:?} covers the pill's band {pill:?}");
}

/// B4 in the whole window (the sidebar beside the page), as Max saw it.
#[gpui::test]
fn b4_a_pilot_dm_and_details_both_fit_in_the_window(cx: &mut TestAppContext) {
    init(cx);
    let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Dm("Lead".into()), nova_shell::Chrome::Mac));
    cx.update(|_, cx| cx.set_reduce_motion(true));
    frames(cx);
    let view = cx.update(|_, cx| super::thread("dm:Lead", cx));
    // 02.png's thread: a person's line with a link run into a word, and an answer with long code spans.
    view.update(cx, |v, cx| {
        v.set_items(vec![
            Item::bubble("tell me about this blog pleasehttps://devin.ai/blog/memory-and-dreaming-and-the-rest-of-the-very-long-path"),
            Item::message(Who::Pilot(Mark::Lead), "5:48 PM", vec![data::t("What's left: open `Coding thread: draw a tree` or start a new `Tree drawing` thread, then `https://devin.ai/blog/memory-and-dreaming-and-the-rest-of-the-very-long-path`.")]),
        ]);
        v.toggle_details(cx);
    });
    for w in [900., 1100., 1300., 1600.] {
        cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(900.)));
        frames(cx);
        let pane = cx.debug_bounds("details-pane").unwrap_or_else(|| panic!("{w}: Details"));
        let rows = cx.debug_bounds("thread-rows").unwrap_or_else(|| panic!("{w}: the rows"));
        assert!(pane.right() <= gpui::px(w) + gpui::px(0.5), "{w}: Details {pane:?} inside the window");
        // The words stand the beside gutter in from the divider, the chat box with them (17:39 walk, 11). At 900 Details
        // covers the page (`side::fit`).
        if w < 1000. {
            continue;
        }
        assert!(rows.right() <= pane.left() + gpui::px(0.5), "{w}: the rows {rows:?} beside Details {pane:?}");
        let column = cx.debug_bounds("composer-column").unwrap_or_else(|| panic!("{w}: the chat box"));
        let gutter = gpui::px(super::view::BESIDE_GUTTER);
        assert!(column.right() <= pane.left() - gutter + gpui::px(0.5), "{w}: the chat box {column:?} stands {gutter:?} in from Details {pane:?}");
    }
}

/// B5 (a coding thread's first page "bugs out", no motion): the page's native web view was made on the first frame of
/// the pane's slide. Making it stalls that frame, so the slide was over before the next one; and a native view does not
/// slide or clip with the column. The pane slides in on the page's ground and the web view comes once it has settled.
#[gpui::test]
fn b5_a_page_slides_in_before_its_web_view_opens(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
    cx.update(|_, cx| cx.set_reduce_motion(false));
    cx.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(900.)));
    frames(cx);
    let page = super::page_panel::html_panel(0, "brief".into(), "Brief".into(), "<p>The brief.</p>", None);
    view.update(cx, |v, cx| v.open_page_panel(page, cx));
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    assert!(cx.debug_bounds("page-panel").is_some(), "the pane is sliding in");
    assert!(cx.debug_bounds("page-panel-web").is_none(), "no web view while it slides");
    nova_kit::motion::skip_ahead(std::time::Duration::from_secs(2));
    frames(cx);
    assert!(cx.debug_bounds("page-panel-web").is_some(), "the web view once the pane is in place");
}
