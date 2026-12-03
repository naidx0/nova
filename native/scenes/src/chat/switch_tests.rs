//! Changing the agent mid-thread (core `context_handoff`): one quiet divider row per change, "Context handoff" or "Model
//! changed" with the two models' names and an arrow, nothing else at rest; a press opens what was handed, read-only; a
//! failed handoff says why and offers Send again; the composer says a handoff before the send, and the send draws its
//! divider at once, which the stored rows then settle.
#![cfg(test)]
use gpui::{px, size, Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext};
use nova_data::sequence_core::context_handoff::State;
use nova_shell::Chrome;

use super::data::{self, Item};
use super::switch::{Handed, Switch};
use super::view::ThreadView;

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
}

fn settle(vcx: &mut VisualTestContext) {
    for _ in 0..4 {
        vcx.run_until_parked();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
}

fn at(vcx: &mut VisualTestContext, sel: String) -> Option<Bounds<Pixels>> {
    vcx.debug_bounds(Box::leak(sel.into_boxed_str()))
}

fn scene<'a>(cx: &'a mut TestAppContext, id: &str) -> (gpui::Entity<ThreadView>, &'a mut VisualTestContext) {
    init(cx);
    let s = crate::registry::find(id).expect("the scene is registered");
    let route = (s.route)();
    let (_nova, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route.clone(), Chrome::Mac));
    vcx.simulate_resize(size(px(s.width), px(s.height)));
    settle(vcx);
    let view = vcx.update(|_, cx| super::thread(crate::pages::surfaces::SAMPLE_THREAD, cx));
    (view, vcx)
}

/// The rows of the view's dividers, in order.
fn dividers(view: &gpui::Entity<ThreadView>, vcx: &mut VisualTestContext) -> Vec<(usize, Switch)> {
    view.read_with(vcx, |v, _| v.model.items.iter().enumerate().filter_map(|(ix, i)| match i { Item::Switch(s) => Some((ix, s.clone())), _ => None }).collect())
}

fn handed(s: &Switch) -> &Handed {
    s.handed.as_ref().expect("a handoff's divider")
}

/// 201g: the model change and the handoff each draw one divider row, nothing else at rest, right above the message the
/// change came with.
#[gpui::test]
fn a_model_change_and_a_handoff_are_one_quiet_divider_row_each(cx: &mut TestAppContext) {
    let (view, vcx) = scene(cx, "201g");
    let rows = dividers(&view, vcx);
    assert_eq!(rows.len(), 2, "{rows:?}");
    let (change, handoff) = (&rows[0], &rows[1]);
    assert!(change.1.handed.is_none(), "the same agent on another model");
    assert_eq!((change.1.from.as_ref(), change.1.to.as_ref()), ("Opus 5.5", "Sonnet 5.5"));
    assert_eq!((handoff.1.from.as_ref(), handoff.1.to.as_ref()), ("Sonnet 5.5", "Gemini 3 Pro"), "the model that held the thread last");
    assert_eq!(handed(&handoff.1).state, State::Delivered);
    for (ix, _) in &rows {
        let line = at(vcx, format!("switch-line-{ix}")).unwrap_or_else(|| panic!("divider {ix} is drawn"));
        assert!(f32::from(line.size.height) <= 40.5, "one row at rest: {line:?}");
        for sel in ["switch-word", "switch-from", "switch-to"] {
            assert!(at(vcx, format!("{sel}-{ix}")).is_some_and(|b| line.contains(&b.center())), "{sel} on divider {ix}'s line");
        }
        for sel in ["switch-handed", "switch-why", "switch-again"] {
            assert!(at(vcx, format!("{sel}-{ix}")).is_none(), "no {sel} at rest");
        }
        let next = view.read_with(vcx, |v, _| v.model.items[ix + 1].clone());
        assert!(matches!(next, Item::Message { who: data::Who::Person { .. }, .. }), "the message the change came with is next: {next:?}");
    }
    let from = at(vcx, format!("switch-from-{}", handoff.0)).unwrap();
    let to = at(vcx, format!("switch-to-{}", handoff.0)).unwrap();
    assert!(from.right() < to.left(), "from, then the arrow, then to");
    assert!(at(vcx, "switch-hint".into()).is_none(), "the picker is on the agent that holds the thread: no hint");
}

/// 201g then a press: the handoff's divider opens what was handed (turns, tokens, what was left out) and the handed text
/// read-only. At the tail the opened text keeps its x in the body and the x closes it; up the thread a second press on
/// the divider closes it.
#[gpui::test]
fn a_press_on_the_handoff_opens_what_was_handed_and_the_handed_text(cx: &mut TestAppContext) {
    let (view, vcx) = scene(cx, "201g");
    let ix = dividers(&view, vcx)[1].0;
    let rows = at(vcx, "thread-rows".into()).expect("the body");
    let line = at(vcx, format!("switch-line-{ix}")).expect("the divider");
    vcx.simulate_click(line.center(), Modifiers::none());
    settle(vcx);
    assert!(handed(&dividers(&view, vcx)[1].1).open);
    let open = at(vcx, format!("switch-handed-{ix}")).expect("what was handed opens under the divider");
    let line = at(vcx, format!("switch-line-{ix}")).expect("the divider, where the opened row put it");
    assert!(open.top() >= line.bottom() - px(0.5), "under the line: {open:?} {line:?}");
    assert!(at(vcx, format!("code-card-{ix}-0")).is_some(), "the handed text, in a read-only card");
    let x = at(vcx, format!("card-close-{ix}:code0")).expect("the handed text's x");
    assert!(x.top() >= rows.top(), "the x is in the body, in reach: {x:?} {rows:?}");
    vcx.simulate_click(x.center(), Modifiers::none());
    settle(vcx);
    assert!(at(vcx, format!("switch-handed-{ix}")).is_none(), "the x closes what was handed with the text");
    let line = at(vcx, format!("switch-line-{ix}")).expect("the divider");
    assert!(line.top() >= rows.top(), "closed, the divider is back in the body: {line:?}");
    vcx.simulate_click(line.center(), Modifiers::none());
    settle(vcx);
    assert!(at(vcx, format!("switch-handed-{ix}")).is_some(), "a press after the x opens it again");

    view.update(vcx, |v, _| v.list.scroll_to(gpui::ListOffset { item_ix: ix - 1, offset_in_item: px(0.) }));
    settle(vcx);
    let line = at(vcx, format!("switch-line-{ix}")).expect("the divider, up the thread");
    vcx.simulate_click(line.center(), Modifiers::none());
    settle(vcx);
    assert!(at(vcx, format!("switch-handed-{ix}")).is_none(), "a second press closes it");
}

#[gpui::test]
fn scene_201go_is_the_handoff_opened(cx: &mut TestAppContext) {
    let (view, vcx) = scene(cx, "201go");
    let ix = dividers(&view, vcx)[1].0;
    assert!(at(vcx, format!("switch-handed-{ix}")).is_some());
    assert!(at(vcx, format!("code-card-{ix}-0")).is_some());
}

/// 201gf: a failed handoff says why in one sentence and offers Send again; the picker still points at that agent, so
/// the composer says, quietly over the box, that the next send hands the thread over.
#[gpui::test]
fn a_failed_handoff_says_why_and_offers_to_send_again(cx: &mut TestAppContext) {
    let (view, vcx) = scene(cx, "201gf");
    let (ix, s) = dividers(&view, vcx)[1].clone();
    assert_eq!((handed(&s).state, handed(&s).reason.as_deref()), (State::Failed, Some("Gemini CLI could not start.")));
    let line = at(vcx, format!("switch-line-{ix}")).expect("the divider");
    let why = at(vcx, format!("switch-why-{ix}")).expect("the sentence");
    let again = at(vcx, format!("switch-again-{ix}")).expect("Send again");
    assert!(why.top() >= line.bottom() - px(0.5) && again.top() >= line.bottom() - px(0.5), "under the divider's line");
    let hint = at(vcx, "switch-hint".into()).expect("the composer's hint");
    let boxed = at(vcx, format!("composer-{}-box", crate::pages::surfaces::SAMPLE_THREAD)).expect("the chat box");
    assert!(hint.bottom() <= boxed.top() + px(0.5), "over the box, never on it: {hint:?} {boxed:?}");
    assert_eq!(view.read_with(vcx, |v, cx| v.switch_hint(cx)).as_deref(), Some("Context handoff to Gemini 3 Pro when you send"));
}

/// 201gp: the send that hands the thread over draws its divider at once, its word shimmering while it is pending.
#[gpui::test]
fn a_pending_handoff_draws_its_divider_at_once(cx: &mut TestAppContext) {
    let (view, vcx) = scene(cx, "201gp");
    let (ix, s) = dividers(&view, vcx)[1].clone();
    assert_eq!(handed(&s).state, State::Pending);
    assert!(at(vcx, format!("switch-line-{ix}")).is_some());
    assert!(at(vcx, format!("switch-why-{ix}")).is_none() && at(vcx, format!("switch-handed-{ix}")).is_none());
}

/// The rows a turn stores draw through the builder that draws a live turn: a `context_handoff` row is a divider, its
/// state row settles it, a `model_change` row is a divider with no handoff.
#[test]
fn stored_rows_draw_the_dividers_and_their_state() {
    let mut b = super::real::Builder::new(false, nova_kit::icons::Mark::Lead);
    let mut items = vec![];
    for v in [
        serde_json::json!({ "type": "model_change", "from": { "agent": "claude", "model": "opus" }, "to": { "agent": "claude", "model": "sonnet" } }),
        serde_json::json!({ "type": "context_handoff", "run": "r1", "from": [{ "agent": "claude", "model": "sonnet" }], "to": { "agent": "codex" }, "state": "pending" }),
        serde_json::json!({ "type": "context_handoff_state", "run": "r1", "state": "failed", "reason": "Codex could not start." }),
    ] {
        b.event(&mut items, &v, 0);
    }
    let rows: Vec<_> = items.iter().filter_map(|i| match i { Item::Switch(s) => Some(s.clone()), _ => None }).collect();
    assert_eq!(rows.len(), 2, "{items:?}");
    assert!(rows[0].handed.is_none());
    assert_eq!((rows[1].to.as_ref(), handed(&rows[1]).state, handed(&rows[1]).reason.as_deref()), ("Codex", State::Failed, Some("Codex could not start.")));
}

/// On the person's data, through the fakes: a turn on Claude, then the picker on Codex. The composer says the handoff
/// before the send; the send draws a pending divider right before the message and restarts the context meter; once
/// Codex took the message the divider is delivered, and a reopened thread draws the same.
#[gpui::test]
fn changing_the_agent_says_so_before_the_send_and_the_send_draws_its_divider(cx: &mut TestAppContext) {
    init(cx);
    cx.executor().allow_parking();
    cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-handoff"), cx));
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let folder = std::env::temp_dir().join(format!("chat-handoff-project-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let id = api.create_thread("Signup form".into(), "claude".into(), None, Some(folder.to_string_lossy().into_owned()), None).unwrap();
    let key = crate::real::thread_key(id);
    let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
    let send = |text: &str, cx: &mut VisualTestContext| {
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| {
            c.set_text(text, cx);
            c.send(cx);
        });
    };
    let idle = |cx: &mut VisualTestContext| {
        for _ in 0..600 {
            cx.run_until_parked();
            if view.read_with(cx, |v, _| v.turn.is_idle() && v.switch_live.is_none()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let api = cx.update(|_, cx| nova_data::api(cx).unwrap());
        let rows: Vec<String> = api.store.lock().unwrap().messages(id, 0, 200).unwrap().into_iter().map(|m| format!("{}:{}:{}", m.role, m.kind, m.body.chars().take(80).collect::<String>())).collect();
        let status = api.store.lock().unwrap().thread(id).unwrap().map(|t| t.status);
        panic!("the turn did not end: {:?} status {status:?} rows {rows:#?}", view.read_with(cx, |v, _| (v.turn.is_idle(), v.switch_live)));
    };
    send("Fix the failing alpha test", cx);
    idle(cx);
    assert!(view.read_with(cx, |v, cx| v.switch_hint(cx)).is_none(), "the agent that holds the thread: nothing to say");
    view.update(cx, |v, cx| {
        v.real_switch("GPT-6.1 Sol", Some(("codex".into(), "gpt-6.1-sol".into())), 0, cx);
        v.context = Some(super::strip::ContextUse { used: 90_000, window: 200_000 });
    });
    assert_eq!(view.read_with(cx, |v, cx| v.switch_hint(cx)).as_deref(), Some("Context handoff to GPT-6.1 Sol when you send"));
    cx.update(|w, cx| w.draw(cx).clear(cx));
    assert!(at(cx, "switch-hint".into()).is_some(), "over the box before the send");
    send("Explain the bravo settings", cx);
    cx.update(|w, cx| w.draw(cx).clear(cx));
    let drawn = view.read_with(cx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Switch(_))));
    assert!(drawn.and_then(|ix| at(cx, format!("switch-line-{ix}"))).is_some(), "the divider is on screen at the send");
    view.read_with(cx, |v, _| {
        let at = v.model.items.iter().position(|i| matches!(i, Item::Switch(_))).expect("the divider, drawn at the send");
        match &v.model.items[at] {
            Item::Switch(s) => assert_eq!((s.from.as_ref(), s.to.as_ref(), handed(s).state), ("Claude", "GPT-6.1 Sol", State::Pending)),
            _ => unreachable!(),
        }
        assert!(matches!(&v.model.items[at + 1], Item::Message { who: data::Who::Person { .. }, .. }), "right before the message: {:?}", v.model.items);
        assert!(v.context.is_none(), "the new session's context starts empty");
    });
    idle(cx);
    let live = dividers(&view, cx);
    assert_eq!(live.len(), 1, "{live:?}");
    let h = handed(&live[0].1);
    assert_eq!(h.state, State::Delivered, "{h:?}");
    assert!(h.delivered.as_ref().is_some_and(|b| b.text.contains("Fix the failing alpha test")), "{h:?}");
    let again = cx.update(|_, cx| data::source(cx).thread(&key));
    let stored: Vec<_> = again.items.iter().filter_map(|i| match i { Item::Switch(s) => Some(s.clone()), _ => None }).collect();
    assert_eq!(stored.len(), 1);
    assert_eq!((stored[0].from.clone(), stored[0].to.clone(), handed(&stored[0]).state), (live[0].1.from.clone(), live[0].1.to.clone(), State::Delivered), "a reopened thread draws the same divider");
}
