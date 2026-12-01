//! 826, review of PR 858 (R1 to R4, adopted): every door that opens a Pilot's DM opens it as that DM, a DM whose
//! Pilot is gone or lives on another computer opens as the thread it still is, and only status pills say anything
//! on hover.
#![cfg(test)]
use super::data::{self, Kind};
use gpui::TestAppContext;
use nova_data::sequence_core::event::AgentEvent;
use nova_data::sequence_core::teammates::Draft;
use nova_shell::{HeaderTitle, Route};

fn boot(tag: &str, cx: &mut TestAppContext) -> std::sync::Arc<nova_data::Api> {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_fakes(tag), cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn mate_and_dm(api: &nova_data::Api) -> (String, i64) {
    let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    (mate.id, dm)
}

/// The model a route opens, read through the same source the pages read.
fn model_of(route: &Route, cx: &mut TestAppContext) -> data::ThreadModel {
    let key = match route {
        Route::Dm(m) => format!("dm:{m}"),
        Route::Channel(k) => k.to_string(),
        other => panic!("{other:?}"),
    };
    cx.update(|cx| data::source(cx).thread(&key))
}

/// R1: a search or palette hit on a removed Pilot's old DM opens the thread it still is, never a blank New thread.
#[gpui::test]
fn r1_a_hit_on_a_removed_pilots_dm_does_not_open_a_blank_new_thread(cx: &mut TestAppContext) {
    let api = boot("r858-1", cx);
    let (mate, dm) = mate_and_dm(&api);
    api.store.lock().unwrap().add_message(dm, "user", "text", "zebrafish note").unwrap();
    api.teammate_remove(mate.clone()).unwrap();
    let route = crate::real::route_of(&api, dm);
    let model = model_of(&route, cx);
    assert!(model.kind != Kind::NewThread, "hit on a removed Pilot's DM opens {route:?} -> a blank New thread");
    assert_eq!(route, Route::Channel(crate::real::thread_key(dm).into()), "a gone Pilot's DM falls back to its thread");
    assert!(!model.items.is_empty(), "its messages are drawn: {route:?}");
}

/// R1d: a Pilot that runs on another computer has no DM here (`Real::thread` leaves it out), so its old DM thread
/// opens as that thread the same way, never as a blank New thread.
#[gpui::test]
fn r1d_a_hit_on_another_devices_pilots_dm_opens_its_thread(cx: &mut TestAppContext) {
    let api = boot("r858-1d", cx);
    let (mate, dm) = mate_and_dm(&api);
    api.store.lock().unwrap().add_message(dm, "user", "text", "zebrafish note").unwrap();
    let mut t = api.teammates_list(None).unwrap().into_iter().find(|t| t.id == mate).unwrap();
    t.device = Some(nova_data::sequence_core::teammates::Device { key: "a".repeat(64), name: "studio".into() });
    api.store.lock().unwrap().put_teammate(&t).unwrap();
    let route = crate::real::route_of(&api, dm);
    let model = model_of(&route, cx);
    assert!(model.kind != Kind::NewThread, "another device's Pilot's DM opens {route:?} -> a blank New thread");
    assert_eq!(route, Route::Channel(crate::real::thread_key(dm).into()), "falls back to its thread: {route:?}");
    assert!(!model.items.is_empty(), "its messages are drawn: {route:?}");
}

/// R2: a DM reached by its thread key (a kept route, a surface) draws the DM's page, not channel chrome.
struct Pages(String, String, std::rc::Rc<std::cell::RefCell<Vec<String>>>);
impl gpui::Render for Pages {
    fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        use gpui::{ParentElement, Styled};
        let mut heads = vec![];
        let mut k = |t: HeaderTitle| match t {
            HeaderTitle::Channel(s) => format!("Channel({s})"),
            HeaderTitle::Plain(s) => format!("Plain({s})"),
            HeaderTitle::Custom(e) => {
                heads.push(gpui::div().h(gpui::px(56.)).child(e));
                "Custom".to_string()
            }
            _ => "other".to_string(),
        };
        let a = super::channel(&self.0, window, cx);
        let b = super::dm(&self.1, window, cx);
        *self.2.borrow_mut() = vec![k(a.title), k(b.title)];
        gpui::div().size_full().children(heads)
    }
}

#[gpui::test]
fn r2_a_dm_reached_by_its_thread_key_has_the_dm_header(cx: &mut TestAppContext) {
    let api = boot("r858-2", cx);
    let (mate, dm) = mate_and_dm(&api);
    let out = std::rc::Rc::new(std::cell::RefCell::new(vec![]));
    let o = out.clone();
    let (_v, vcx) = cx.add_window_view(move |_, _| Pages(crate::real::thread_key(dm), mate.clone(), o));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let got = out.borrow().clone();
    assert_eq!(got[0], got[1], "the same DM draws two different headers: {got:?}");
    assert_eq!(got[0], "Custom", "the Pilot's mark and name, not '# Scout': {got:?}");
    // Good Company BRAND.md 10 (Nov 19 2026): a channel's top bar is a custom pill too, so tell them by the pill drawn.
    assert!(vcx.debug_bounds("dm-title").is_some() && vcx.debug_bounds("channel-title").is_none(), "both draw the DM's pill, never a channel's");
}

/// R3: a notification for a run that failed in a Pilot's DM opens that DM.
#[gpui::test]
fn r3_a_notification_from_a_dm_opens_the_dm(cx: &mut TestAppContext) {
    let api = boot("r858-3", cx);
    let (mate, dm) = mate_and_dm(&api);
    let plain = api.create_thread("Parser".into(), "claude".into(), None, None, None).unwrap();
    for t in [dm, plain] {
        api.store.lock().unwrap().record_event(t, "claude", "2026-11-11", &AgentEvent::Error { message: "boom".into() }).unwrap();
    }
    let notes = crate::pages::foundations::notifications::Notes::real(api.clone());
    let acts: Vec<String> = notes.notes.iter().map(|n| format!("{:?}", n.act)).collect();
    assert!(acts.len() >= 2, "each failed run made a note: {acts:?}");
    assert!(acts.iter().any(|a| a.contains(&format!("Dm(\"{mate}\")"))), "a DM's note opens Route::Dm: {acts:?}");
    let ch = format!("Channel(\"{}\")", crate::real::thread_key(plain));
    assert!(acts.iter().any(|a| a.contains(&ch)), "control: a plain thread's note opens its channel: {acts:?}");
}

struct Holder(gpui::Entity<super::view::ThreadView>);
impl gpui::Render for Holder {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        use gpui::{ParentElement, Styled};
        gpui::div().size_full().child(self.0.clone())
    }
}

fn hover(vcx: &mut gpui::VisualTestContext, sel: &'static str) {
    vcx.simulate_mouse_move(gpui::point(gpui::px(1.), gpui::px(1.)), None, gpui::Modifiers::none());
    vcx.executor().advance_clock(std::time::Duration::from_millis(600));
    vcx.run_until_parked();
    let at = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
    vcx.simulate_mouse_move(at.center(), None, gpui::Modifiers::none());
    vcx.executor().advance_clock(std::time::Duration::from_millis(600));
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
}

/// R4: a pill that is no status (a thumbs up) says nothing on hover; a status pill in a group chat says its status.
#[gpui::test]
fn r4_only_status_pills_have_a_tooltip_in_a_group(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let view = cx.update(|cx| super::thread("dm:group-solo", cx));
    let (_root, vcx) = cx.add_window_view({
        let view = view.clone();
        move |_, _| Holder(view)
    });
    let seen = nova_data::sequence_core::groupchat::STATUS_REACTIONS.iter().find(|(n, _)| *n == "seen").unwrap().1;
    let ix = view.update(vcx, |v, _| {
        // Groups post messages (triage, Nov 13 2026): the status pills plant on the person's first post.
        let ix = v.model.items.iter().position(|i| matches!(i, data::Item::Message { who: data::Who::Person { .. }, .. })).unwrap();
        let mut items = v.model.items.clone();
        if let data::Item::Bubble { reactions, .. } | data::Item::Message { reactions, .. } = &mut items[ix] {
            *reactions = vec![
                data::Reaction { emoji: "\u{1F44D}".into(), count: 1, mine: false, agents: vec![] },
                data::Reaction { emoji: seen.into(), count: 1, mine: false, agents: vec![] },
            ];
        }
        v.set_items(items);
        ix
    });
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let sel = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    hover(vcx, sel(format!("reaction-{ix}-0")));
    let tips: Vec<String> = vcx.debug_selectors().into_iter().map(|s| s.0).filter(|s| s.starts_with("tooltip-")).collect();
    assert!(tips.is_empty(), "a thumbs up says nothing: {tips:?}");
    hover(vcx, sel(format!("reaction-{ix}-1")));
    let tip = vcx.debug_bounds("tooltip-Seen");
    let pill = vcx.debug_bounds(sel(format!("reaction-{ix}-1"))).unwrap();
    assert!(tip.is_some(), "a group's Seen pill says Seen");
    let tip = tip.unwrap();
    assert!(tip.top() >= pill.top(), "the tooltip sits at or under the pointer, not above the pill: {tip:?} {pill:?}");
}

/// The router's page for a route, drawn as the app draws it (`pages::page`); keeps the last header it drew.
struct Router(Route, std::rc::Rc<std::cell::RefCell<String>>);
impl gpui::Render for Router {
    fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        use gpui::{ParentElement, Styled};
        let page = crate::pages::page(&self.0, crate::SceneFlags::default(), window, cx);
        let mut head = None;
        *self.1.borrow_mut() = match page.title {
            HeaderTitle::Channel(s) => format!("# {s}"),
            HeaderTitle::Plain(s) => s.to_string(),
            HeaderTitle::Custom(e) => {
                head = Some(gpui::div().h(gpui::px(56.)).child(e));
                "Custom".into()
            }
            _ => "other".into(),
        };
        gpui::div().size_full().children(head).child(page.body)
    }
}

/// Opens `route` through the router: the skeleton frame, the load after it, and one frame of the loaded page.
fn open(route: Route, cx: &mut TestAppContext) -> (std::rc::Rc<std::cell::RefCell<String>>, &mut gpui::VisualTestContext) {
    let title = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let t = title.clone();
    let (_v, vcx) = cx.add_window_view(move |_, _| Router(route, t));
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    (title, vcx)
}

/// Every chat view the store keeps, by key: what a redraw must leave alone.
fn views(vcx: &mut gpui::VisualTestContext) -> Vec<(String, gpui::EntityId)> {
    vcx.update(|_, cx| {
        let mut v: Vec<_> = super::store(cx).views.iter().map(|(k, e)| (k.to_string(), e.entity_id())).collect();
        v.sort();
        v
    })
}

/// The view a person types into on a route: the one the router keeps under the route's key, else the DM's own.
fn drawn(vcx: &mut gpui::VisualTestContext, key: &str, mate: &str) -> gpui::Entity<super::view::ThreadView> {
    vcx.update(|_, cx| {
        let s = super::store(cx);
        s.views.get(key).or_else(|| s.views.get(format!("dm:{mate}").as_str())).cloned().expect("a view is drawn")
    })
}

/// X1 (review 858 round 2): a Pilot's DM kept on its `t<id>` route draws the same view frame after frame, never a
/// fresh one per redraw.
#[gpui::test]
fn x1_a_dm_on_its_thread_route_keeps_its_view_across_frames(cx: &mut TestAppContext) {
    let api = boot("r858-x1", cx);
    let (mate, dm) = mate_and_dm(&api);
    let key = crate::real::thread_key(dm);
    let (title, vcx) = open(Route::Channel(key.clone().into()), cx);
    assert_eq!(*title.borrow(), "Custom", "the DM's header");
    assert!(vcx.debug_bounds("dm-title").is_some(), "the DM's own pill");
    let first = views(vcx);
    assert!(first.iter().any(|(k, _)| *k == format!("dm:{mate}")), "the DM's own view draws it: {first:?}");
    assert!(!first.iter().any(|(k, _)| *k == key), "no second view of the DM under its thread key: {first:?}");
    for frame in 2..=4 {
        vcx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(views(vcx), first, "frame {frame} rebuilt a view");
    }
}

/// X4: what the person typed in that DM is still there after a redraw.
#[gpui::test]
fn x4_a_dm_on_its_thread_route_keeps_the_draft_over_a_redraw(cx: &mut TestAppContext) {
    let api = boot("r858-x4", cx);
    let (mate, dm) = mate_and_dm(&api);
    let key = crate::real::thread_key(dm);
    let (_title, vcx) = open(Route::Channel(key.clone().into()), cx);
    let view = drawn(vcx, &key, &mate);
    view.update_in(vcx, |v, window, cx| {
        let f = v.composer.read(cx).area.read(cx).focus_handle_ref().clone();
        window.focus(&f, cx)
    });
    vcx.run_until_parked();
    vcx.simulate_input("half a thought");
    vcx.run_until_parked();
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    let now = drawn(vcx, &key, &mate);
    let text = now.read_with(vcx, |v, cx| v.composer.read(cx).text(cx));
    assert_eq!(text, "half a thought", "the draft is lost on a redraw");
}

/// X2: a removed Pilot's old DM opens as the thread it is, under its own name, never "# " with none.
#[gpui::test]
fn x2_a_removed_pilots_dm_opens_under_its_name(cx: &mut TestAppContext) {
    let api = boot("r858-x2", cx);
    let (mate, dm) = mate_and_dm(&api);
    api.store.lock().unwrap().add_message(dm, "user", "text", "zebrafish note").unwrap();
    api.teammate_remove(mate).unwrap();
    let route = crate::real::route_of(&api, dm);
    let key = match &route {
        Route::Channel(k) => k.to_string(),
        other => panic!("a removed Pilot's DM opens as its thread: {other:?}"),
    };
    let (title, vcx) = open(route, cx);
    // Contract change (Good Company BRAND.md 10, Nov 19 2026; was "# Scout" as plain text): the thread's name sits in
    // the top bar's pill, its hashtag first.
    assert_eq!(*title.borrow(), "Custom", "the thread's pill");
    assert!(vcx.debug_bounds("channel-title").is_some() && vcx.debug_bounds("dm-title").is_none(), "a thread's pill, not a DM's");
    let name = vcx.update(|_, cx| {
        let view = super::store(cx).views.get(key.as_str()).cloned();
        view.map(|v| v.read(cx).model.name.to_string())
    });
    assert_eq!(name.as_deref(), Some("Scout"), "the header names the thread");
}

/// Walk r4 (21, 22: "what model did it use? What's it running on?"): a sub-thread a Pilot started on a model shows that
/// model in its chat box, and its agent in the people list reads "Haiku 5.5 on Claude Code", not only "Claude Code".
#[gpui::test]
fn a_sub_thread_shows_the_model_it_ran_on_and_where(cx: &mut TestAppContext) {
    let api = boot("walkr4-r-model", cx);
    let (_, dm) = mate_and_dm(&api);
    let child = {
        let s = api.store.lock().unwrap();
        let child = s.create_thread("Map the docs", "claude", Some(dm)).unwrap();
        s.add_message(child, "agent", "model", r#"{"type":"model","model":"claude-haiku-5-5","effort":null,"label":"Haiku 5.5"}"#).unwrap();
        s.add_message(child, "user", "text", "map the docs").unwrap();
        child
    };
    let model = model_of(&Route::Channel(crate::real::thread_key(child).into()), cx);
    assert_eq!(model.model.as_ref(), "Haiku 5.5", "its chat box names the model it ran on");
    let chips: Vec<String> = model.members.as_ref().map(|m| m.agents.iter().map(|a| a.name.to_string()).collect()).unwrap_or_default();
    assert_eq!(chips, ["Haiku 5.5 on Claude Code"], "and where it runs");
}
