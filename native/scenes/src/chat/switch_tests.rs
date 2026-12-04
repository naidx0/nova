//! Changing the agent mid-thread (core `context_handoff`): one quiet divider row per change, "Context handoff" or "Model
//! changed" with the two models' names and an arrow, nothing else at rest; a press opens what was handed in a popover; a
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

/// The open popover of the divider at `ix` hangs off its line, never over it, and under the thread's header, never over
/// it; as wide as the line, and what it draws fits the popover (nothing cut).
fn off_the_line(vcx: &mut VisualTestContext, ix: usize, line: Bounds<Pixels>) {
    let pop = at(vcx, format!("switch-handed-{ix}")).expect("what was handed, drawn");
    let placed = vcx.update(|_, cx| nova_kit::overlays::placed(cx)).expect("the popover is placed").0;
    let (top, bottom) = (px(placed.y), px(placed.bottom()));
    assert!(bottom <= line.top() + px(0.5) || top >= line.bottom() - px(0.5), "it hangs off the line, never over it: {placed:?} {line:?}");
    let rows = at(vcx, "thread-rows".into()).expect("the thread's body, under its header");
    assert!(top >= rows.top() - px(0.5), "under the header, never over it: {placed:?} {rows:?}");
    assert!(pop.top() >= top - px(0.5) && pop.bottom() <= bottom + px(0.5), "its content fits it: {pop:?} {placed:?}");
    assert!((pop.size.width - line.size.width).abs() < px(1.), "as wide as the divider: {pop:?} {line:?}");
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
    assert_eq!(change.1.names(), ("Opus 5.5".into(), "Sonnet 5.5".into()));
    assert_eq!(handoff.1.names(), ("Sonnet 5.5".into(), "Gemini 3 Pro".into()), "the model that held the thread last");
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
/// read-only, in a popover hung from the line; the thread under it does not move. A second press on the line, Escape or
/// the text's own x closes it.
#[gpui::test]
fn a_press_on_the_handoff_opens_what_was_handed_and_the_handed_text(cx: &mut TestAppContext) {
    let (view, vcx) = scene(cx, "201g");
    let ix = dividers(&view, vcx)[1].0;
    let line = at(vcx, format!("switch-line-{ix}")).expect("the divider");
    let open = |vcx: &mut VisualTestContext| vcx.update(|_, cx| nova_kit::overlays::is_open(super::switch::HANDED, cx));
    vcx.simulate_click(line.center(), Modifiers::none());
    settle(vcx);
    assert!(open(vcx), "a press opens what was handed");
    assert_eq!(at(vcx, format!("switch-line-{ix}")), Some(line), "the thread under it does not move");
    off_the_line(vcx, ix, line);
    assert!(at(vcx, format!("code-card-{ix}-0")).is_some(), "the handed text, in a read-only card");

    vcx.simulate_click(line.center(), Modifiers::none());
    settle(vcx);
    assert!(!open(vcx), "a second press on the line closes it");

    vcx.simulate_click(line.center(), Modifiers::none());
    settle(vcx);
    vcx.simulate_keystrokes("escape");
    settle(vcx);
    assert!(!open(vcx), "Escape closes it");

    vcx.simulate_click(line.center(), Modifiers::none());
    settle(vcx);
    let x = at(vcx, format!("card-close-{ix}:code0")).expect("the handed text's x");
    vcx.simulate_click(x.center(), Modifiers::none());
    settle(vcx);
    assert!(!open(vcx), "the text's x closes what was handed with it");
    vcx.simulate_click(line.center(), Modifiers::none());
    settle(vcx);
    assert!(at(vcx, format!("code-card-{ix}-0")).is_some(), "opened again, the handed text is back");
}

/// 201go: the handoff's popover open, hung from the divider, which stays in view.
#[gpui::test]
fn scene_201go_is_the_handoff_opened(cx: &mut TestAppContext) {
    let (view, vcx) = scene(cx, "201go");
    let ix = dividers(&view, vcx)[1].0;
    let line = at(vcx, format!("switch-line-{ix}")).expect("the divider");
    let rows = at(vcx, "thread-rows".into()).expect("the body");
    assert!(line.top() >= rows.top() && line.bottom() <= rows.bottom(), "the divider stays in view: {line:?} {rows:?}");
    off_the_line(vcx, ix, line);
    assert!(at(vcx, format!("code-card-{ix}-0")).is_some());
}

/// 201go: the open popover builds its handed text once, when it opens, never on a redraw.
#[gpui::test]
fn the_open_popover_builds_its_text_once(cx: &mut TestAppContext) {
    let (view, vcx) = scene(cx, "201go");
    let ix = dividers(&view, vcx)[1].0;
    assert!(at(vcx, format!("code-card-{ix}-0")).is_some(), "control: the handed text is drawn");
    let built = super::items::codes_built();
    for _ in 0..6 {
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
    assert!(at(vcx, format!("code-card-{ix}-0")).is_some(), "still open");
    assert_eq!(super::items::codes_built(), built, "six frames of the open popover: its text is not built again");
}

/// 201gf: a failed handoff says why in one sentence and offers Send again; the picker still points at that agent, so
/// the composer says, quietly over the box, that the next send hands the thread over.
#[gpui::test]
fn a_failed_handoff_says_why_and_offers_to_send_again(cx: &mut TestAppContext) {
    let (view, vcx) = scene(cx, "201gf");
    let (ix, s) = dividers(&view, vcx)[1].clone();
    assert_eq!((handed(&s).state, handed(&s).reason.as_deref()), (State::Failed, Some("Antigravity could not start.")));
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
    assert_eq!((rows[1].names().1.as_ref(), handed(&rows[1]).state, handed(&rows[1]).reason.as_deref()), ("Codex", State::Failed, Some("Codex could not start.")));
}

/// On the person's data, through the fakes: a turn on Claude, then the picker on Codex. The composer says the handoff
/// before the send; the send draws a pending divider right before the message and restarts the context meter; once
/// Codex took the message the divider is delivered, and a reopened thread draws the same.
#[gpui::test]
fn changing_the_agent_says_so_before_the_send_and_the_send_draws_its_divider(cx: &mut TestAppContext) {
    changing_the_agent(cx, false);
}

/// A thread made from New is a chat of the person and its agent, and its sends are that chat's turns: the pick moves the
/// chat's agent, and the box, the divider and the reopened thread say the handoff all the same.
#[gpui::test]
fn a_thread_from_new_says_the_handoff_before_the_send_and_draws_its_divider(cx: &mut TestAppContext) {
    changing_the_agent(cx, true);
}

/// A thread on the person's data through the fakes, open in a window. `chat`: a chat of the person and Claude on Opus, as
/// New makes it; else a thread from before chats. Its folder lives as long as the returned dir.
fn opened<'a>(cx: &'a mut TestAppContext, chat: bool, tag: &str) -> (gpui::Entity<ThreadView>, &'a mut VisualTestContext, i64, nova_data::testing::TestDir) {
    use nova_data::sequence_core::group::{AgentOrigin, ChatMember};
    init(cx);
    cx.executor().allow_parking();
    cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes(tag), cx));
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let dir = nova_data::testing::TestDir::new(tag);
    let folder = dir.path().join("project");
    std::fs::create_dir_all(&folder).unwrap();
    let id = api.create_thread("Signup form".into(), "claude".into(), None, Some(folder.to_string_lossy().into_owned()), None).unwrap();
    if chat {
        let s = api.store.lock().unwrap();
        let room = s.ensure_thread_chat(id).unwrap();
        s.add_chat_member(&room, &ChatMember::person("me", "Ana Ruiz")).unwrap();
        s.add_chat_member(&room, &ChatMember::agent("claude", "Claude Code", "claude", AgentOrigin::AddedBy { by: "me".into() })).unwrap();
        s.set_member_model(&room, "claude", &nova_data::sequence_core::groupchat::MemberModel { model: "opus".into(), effort: None }).unwrap();
    }
    let key = crate::real::thread_key(id);
    let (view, vcx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
    (view, vcx, id, dir)
}

/// The person types `text` in the box and sends it.
fn send(view: &gpui::Entity<ThreadView>, text: &str, cx: &mut VisualTestContext) {
    let composer = view.read_with(cx, |v, _| v.composer.clone());
    composer.update(cx, |c, cx| {
        c.set_text(text, cx);
        c.send(cx);
    });
}

/// Until the turn has ended and its divider settled.
fn idle(view: &gpui::Entity<ThreadView>, id: i64, cx: &mut VisualTestContext) {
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
}

/// A turn on Claude, the pick moved to Codex, a send. `chat`: the thread is a chat of the person and Claude, as New makes
/// it, so the pick moves the chat's agent; else a thread from before chats, whose own agent switches.
fn changing_the_agent(cx: &mut TestAppContext, chat: bool) -> (gpui::Entity<ThreadView>, &mut VisualTestContext, i64) {
    let (view, cx, id, _dir) = opened(cx, chat, if chat { "chat-handoff-new" } else { "chat-handoff" });
    let key = crate::real::thread_key(id);
    let send = |text: &str, cx: &mut VisualTestContext| send(&view, text, cx);
    let idle = |cx: &mut VisualTestContext| idle(&view, id, cx);
    send("Fix the failing alpha test", cx);
    idle(cx);
    assert!(view.read_with(cx, |v, cx| v.switch_hint(cx)).is_none(), "the agent that holds the thread: nothing to say");
    view.update(cx, |v, cx| {
        let ids = Some(("codex".into(), "gpt-6.1-sol".into()));
        if chat {
            v.set_agent_model("claude", "GPT-6.1 Sol", ids, 0, cx);
        } else {
            v.real_switch("GPT-6.1 Sol", ids, 0, cx);
        }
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
            // Both ran on Opus and name it. The older thread had no pick: it now runs its agent's first listed model, the
            // one its header already named, so the divider names that model and no longer just the agent.
            Item::Switch(s) => assert_eq!((s.names(), handed(s).state), (("Opus 5.5".into(), "GPT-6.1 Sol".into()), State::Pending)),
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
    (view, cx, id)
}

/// An idle thread with a divider and the hint over its box reads nothing to draw them: the pick, its stored effort and
/// the models' names are read once, when the thread opens or the pick changes, never on a redraw.
#[gpui::test]
fn an_idle_thread_draws_its_divider_and_hint_without_a_read_per_frame(cx: &mut TestAppContext) {
    use crate::pages::foundations::model_menu::registry_reads;
    let (view, vcx, id) = changing_the_agent(cx, true);
    view.update(vcx, |v, cx| v.set_agent_model("codex", "Opus 5.5", Some(("claude".into(), "opus".into())), 0, cx));
    // Reopened, as after a restart: the view holds no effort of its own, so the thread's stored one is read.
    let (store, registry) = (super::switch::reads(), registry_reads());
    let key = crate::real::thread_key(id);
    let (view, vcx) = vcx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
    // Tall enough for the whole thread: the fake's reply after the handoff is long.
    vcx.simulate_resize(size(px(1400.), px(4400.)));
    settle(vcx);
    assert!(view.read_with(vcx, |v, _| v.model.real.as_ref().is_some_and(|r| r.effort.is_none())), "the reopened view holds no effort");
    let ix = dividers(&view, vcx).first().map(|d| d.0).expect("the stored divider");
    assert!(at(vcx, format!("switch-line-{ix}")).is_some(), "control: the divider is drawn");
    assert!(at(vcx, "switch-hint".into()).is_some(), "control: the hint is drawn");
    assert!(super::switch::reads() > store && registry_reads() > registry, "control: the open read the pick and the names");
    let (store, registry) = (super::switch::reads(), registry_reads());
    for _ in 0..6 {
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
    assert_eq!(super::switch::reads(), store, "six frames of the idle thread: no store read for the pick or its effort");
    assert_eq!(registry_reads(), registry, "six frames of the idle thread: no read of the model registry for the names");
}

/// A thread from New with a second person in it: a message that calls only that person runs no agent, so it draws no
/// divider and leaves none pending; the box still says the handoff for the next send that calls the agent.
#[gpui::test]
fn a_message_that_calls_only_a_person_draws_no_divider(cx: &mut TestAppContext) {
    use nova_data::sequence_core::group::ChatMember;
    let (view, cx, id, _dir) = opened(cx, true, "chat-handoff-person");
    send(&view, "Fix the failing alpha test", cx);
    idle(&view, id, cx);
    let api = cx.update(|_, cx| nova_data::api(cx).unwrap());
    api.store.lock().unwrap().add_chat_member(&nova_data::sequence_core::groupchat::chat_id_of(id), &ChatMember::person("bo", "Bo Chen")).unwrap();
    view.update(cx, |v, cx| v.set_agent_model("claude", "GPT-6.1 Sol", Some(("codex".into(), "gpt-6.1-sol".into())), 0, cx));
    assert!(view.read_with(cx, |v, cx| v.switch_hint(cx)).is_some(), "control: the next send to the agent hands off");
    send(&view, "@Bo Chen can you check the copy?", cx);
    for _ in 0..4 {
        cx.run_until_parked();
    }
    assert!(dividers(&view, cx).is_empty(), "a message to a person hands nothing over: {:?}", dividers(&view, cx));
    assert!(view.read_with(cx, |v, _| v.switch_live.is_none()), "no divider waits on a turn that never runs");
    assert!(api.store.lock().unwrap().context_handoffs(id).unwrap().is_empty(), "nothing stored either");
    assert_eq!(view.read_with(cx, |v, cx| v.switch_hint(cx)).as_deref(), Some("Context handoff to GPT-6.1 Sol when you send"));
}

/// A thread from New, the same agent on another model: the send draws "Model changed" over the message at once, before
/// the reply, and the reopened thread draws the same.
#[gpui::test]
fn a_thread_from_new_on_another_model_draws_model_changed_at_the_send(cx: &mut TestAppContext) {
    let (view, cx, id, _dir) = opened(cx, true, "chat-handoff-model");
    send(&view, "Fix the failing alpha test", cx);
    idle(&view, id, cx);
    view.update(cx, |v, cx| v.set_agent_model("claude", "Sonnet 5.5", Some(("claude".into(), "sonnet".into())), 0, cx));
    assert!(view.read_with(cx, |v, cx| v.switch_hint(cx)).is_none(), "a model change is said by its divider alone");
    send(&view, "Explain the bravo settings", cx);
    let drawn = dividers(&view, cx);
    assert_eq!(drawn.len(), 1, "the divider is there at the send: {:?}", view.read_with(cx, |v, _| v.model.items.clone()));
    let (ix, s) = drawn[0].clone();
    assert!(s.handed.is_none(), "the same agent: Model changed, no handoff");
    assert_eq!(s.names(), ("Opus 5.5".into(), "Sonnet 5.5".into()));
    assert!(view.read_with(cx, |v, _| matches!(&v.model.items[ix + 1], Item::Message { who: data::Who::Person { .. }, .. })), "right before the message");
    idle(&view, id, cx);
    assert_eq!(dividers(&view, cx).len(), 1);
    let again = cx.update(|_, cx| data::source(cx).thread(&crate::real::thread_key(id)));
    let stored: Vec<_> = again.items.iter().filter_map(|i| match i { Item::Switch(s) => Some(s.clone()), _ => None }).collect();
    assert_eq!(stored.len(), 1, "{stored:?}");
    assert_eq!((stored[0].handed.is_none(), stored[0].names()), (true, ("Opus 5.5".into(), "Sonnet 5.5".into())));
}

/// How many of the person's messages in `items` read `text`.
fn asks(items: &[Item], text: &str) -> usize {
    items
        .iter()
        .filter(|i| match i {
            Item::Message { who: data::Who::Person { .. }, body, .. } => body.iter().map(|s| match s { data::Span::Text(t) => t.to_string(), data::Span::Mention { name, .. } => format!("@{name}") }).collect::<String>() == text,
            _ => false,
        })
        .count()
}

/// The picker on Codex's `model`: a thread from New moves its chat's agent `member`, an older thread switches its own.
fn pick(view: &gpui::Entity<ThreadView>, member: &str, name: &str, model: &str, cx: &mut VisualTestContext) {
    let api = cx.update(|_, cx| nova_data::api(cx).unwrap());
    view.update(cx, |v, cx| {
        let ids = Some(("codex".into(), model.into()));
        let chat = v.real_thread().is_some_and(|id| super::real::group_for_thread(&api, id).is_some());
        if chat {
            v.set_agent_model(member, name, ids, 0, cx);
        } else {
            v.real_switch(name, ids, 0, cx);
        }
    });
}

/// A thread on Claude, then a handoff to Codex that fails (Codex cannot start): its divider says so and offers Send
/// again. Returns the divider's place.
fn failed_to_codex(view: &gpui::Entity<ThreadView>, id: i64, cx: &mut VisualTestContext) -> usize {
    send(view, "Fix the failing alpha test", cx);
    idle(view, id, cx);
    std::env::set_var("FAKE_DIE_ON", "initialize");
    pick(view, "claude", "GPT-6.1 Sol", "gpt-6.1-sol", cx);
    send(view, "Explain the bravo settings", cx);
    idle(view, id, cx);
    std::env::remove_var("FAKE_DIE_ON");
    let (ix, s) = dividers(view, cx).last().cloned().expect("the handoff's divider");
    assert_eq!((handed(&s).state, handed(&s).reason.as_deref()), (State::Failed, Some("Codex could not start.")));
    settle(cx);
    assert!(at(cx, format!("switch-again-{ix}")).is_some(), "Send again is offered");
    ix
}

/// Send again on a failed handoff sends the person's message once more, to the model the picker points at now: the thread
/// then shows the message once under one divider naming that model, live and reopened.
#[gpui::test]
fn send_again_shows_the_message_once_under_one_divider_naming_the_pick(cx: &mut TestAppContext) {
    send_again(cx, true);
}

/// The same in a thread from before chats, whose sends are its own turns.
#[gpui::test]
fn send_again_in_an_older_thread_shows_the_message_once_under_one_divider(cx: &mut TestAppContext) {
    send_again(cx, false);
}

fn send_again(cx: &mut TestAppContext, chat: bool) {
    let (view, cx, id, _dir) = opened(cx, chat, if chat { "chat-handoff-again" } else { "chat-handoff-again-own" });
    let ix = failed_to_codex(&view, id, cx);
    // The picker moves to another Codex model before the person presses Send again.
    pick(&view, "codex", "GPT-6 Luna", "gpt-6-luna", cx);
    settle(cx);
    let again = at(cx, format!("switch-again-{ix}")).expect("Send again");
    cx.simulate_click(again.center(), Modifiers::none());
    idle(&view, id, cx);
    let check = |items: &[Item], when: &str| {
        let rows: Vec<Switch> = items.iter().filter_map(|i| match i { Item::Switch(s) => Some(s.clone()), _ => None }).collect();
        assert_eq!(rows.len(), 1, "{when}: one divider: {rows:?}");
        assert_eq!((rows[0].names().1.as_ref(), handed(&rows[0]).state), ("GPT-6 Luna", State::Delivered), "{when}: {rows:?}");
        assert_eq!(asks(items, "Explain the bravo settings"), 1, "{when}: the message once: {items:#?}");
    };
    check(&view.read_with(cx, |v, _| v.model.items.clone()), "live");
    let reopened = cx.update(|_, cx| data::source(cx).thread(&crate::real::thread_key(id)));
    check(&reopened.items, "reopened");
}

/// Send again when the send cannot start (no agent on this computer can answer now): the divider stays failed with its
/// message and Send again, and nothing is stored.
#[gpui::test]
fn send_again_that_cannot_send_leaves_the_divider_failed(cx: &mut TestAppContext) {
    let (view, cx, id, _dir) = opened(cx, true, "chat-handoff-again-refused");
    let ix = failed_to_codex(&view, id, cx);
    let api = cx.update(|_, cx| nova_data::api(cx).unwrap());
    let rows = api.store.lock().unwrap().messages(id, 0, 500).unwrap().len();
    cx.update(|_, cx| {
        let clis = crate::pages::settings::clis::clis(cx).expect("the agent programs");
        clis.update(cx, |c, _| {
            c.list.clear();
            c.checking = false;
            c.checked = true;
        });
    });
    view.update(cx, |v, cx| v.send_switch_again(ix, cx));
    settle(cx);
    let (at_ix, s) = dividers(&view, cx).last().cloned().expect("the divider");
    assert_eq!((at_ix, handed(&s).state), (ix, State::Failed), "still failed, where it was");
    assert_eq!(asks(&view.read_with(cx, |v, _| v.model.items.clone()), "Explain the bravo settings"), 1, "its message stays");
    assert!(at(cx, format!("switch-again-{ix}")).is_some(), "Send again is still offered");
    assert!(view.read_with(cx, |v, _| v.switch_live.is_none()), "no divider waits");
    assert_eq!(api.store.lock().unwrap().messages(id, 0, 500).unwrap().len(), rows, "nothing stored");
}

/// Send again on a failed handoff whose message carried a file: the agent is given the same file as the first send was,
/// and the message draws as the first send drew it, with no "Attached file:" line of the prompt in it.
#[gpui::test]
fn send_again_gives_the_agent_the_files_of_the_first_send(cx: &mut TestAppContext) {
    send_again_with_a_file(cx, true);
}

/// The same in a thread from before chats.
#[gpui::test]
fn send_again_in_an_older_thread_gives_the_agent_the_files_of_the_first_send(cx: &mut TestAppContext) {
    send_again_with_a_file(cx, false);
}

fn send_again_with_a_file(cx: &mut TestAppContext, chat: bool) {
    let (view, cx, id, dir) = opened(cx, chat, if chat { "chat-handoff-again-file" } else { "chat-handoff-again-file-own" });
    let log = dir.path().join("prompts.jsonl");
    std::env::set_var("FAKE_PROMPT_LOG", &log);
    let file = dir.path().join("project").join("notes.md");
    std::fs::write(&file, "bravo: 3\n").unwrap();
    send(&view, "Fix the failing alpha test", cx);
    idle(&view, id, cx);
    std::env::set_var("FAKE_DIE_ON", "initialize");
    pick(&view, "claude", "GPT-6.1 Sol", "gpt-6.1-sol", cx);
    let text = "Explain the bravo settings in [[file:notes.md]]";
    // The person's last message as the item holds it.
    let person = |items: &[Item]| {
        items.iter().rev().find_map(|i| match i {
            Item::Message { who: data::Who::Person { .. }, body, .. } => Some(body.iter().map(|s| match s { data::Span::Text(t) => t.to_string(), data::Span::Mention { name, .. } => format!("@{name}") }).collect::<String>()),
            Item::Bubble { text, .. } => Some(text.to_string()),
            _ => None,
        }).expect("the person's message")
    };
    view.update(cx, |v, cx| v.real_send(text.into(), vec![file.clone()], cx));
    // The item the send drew, before the turn's end reads the stored rows (which keep the agent's lines) back.
    let first = person(&view.read_with(cx, |v, _| v.model.items.clone()));
    idle(&view, id, cx);
    std::env::remove_var("FAKE_DIE_ON");
    assert_eq!(first, text, "control: the first send draws the words as typed");
    let (ix, s) = dividers(&view, cx).last().cloned().expect("the handoff's divider");
    assert_eq!(handed(&s).state, State::Failed, "control: the handoff failed");
    let before = std::fs::read_to_string(&log).unwrap_or_default().lines().count();
    view.update(cx, |v, cx| v.send_switch_again(ix, cx));
    let again = person(&view.read_with(cx, |v, _| v.model.items.clone()));
    idle(&view, id, cx);
    // The turn's prompt, not the memory note Codex writes after it.
    let given: Vec<String> = std::fs::read_to_string(&log).unwrap_or_default().lines().skip(before).map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()["text"].as_str().unwrap_or_default().to_string()).filter(|t| t.contains("<handoff>") && !t.starts_with("You keep a memory")).collect();
    assert_eq!(given.len(), 1, "one turn on Codex: {given:#?}");
    assert_eq!(given[0].matches("Explain the bravo settings").count(), 1, "the message once, not also as a handed turn: {}", given[0]);
    // The new message: the last time the prompt says the person's words (a chat's prompt quotes the conversation).
    let message = given[0].rsplit("Explain the bravo settings").next().unwrap_or_default();
    let line = format!("Attached file: {}", file.display());
    assert_eq!(message.matches(&line).count(), 1, "the agent is given the file once, as the first send gave it: {}", given[0]);
    assert_eq!(again, first, "live: Send again draws the message as the first send drew it, with no attachment line");
    // A stored message keeps the lines the agent was given; its row draws it without them (`refs::attached`).
    let reopened = cx.update(|_, cx| data::source(cx).thread(&crate::real::thread_key(id)));
    let (drawn, files) = super::refs::attached(&person(&reopened.items));
    assert_eq!((drawn.as_str(), files), (text, vec![file.clone()]), "reopened: the words as typed, the file as attached");
}

/// A divider drawn before its agent reported its models reads the raw model id; once the agent reports them, the divider
/// names the model, with no read of the thread again.
#[gpui::test]
fn a_divider_names_a_model_its_agent_reports_after_the_first_draw(cx: &mut TestAppContext) {
    use nova_data::sequence_core::context_handoff::Side;
    let (_view, _cx, _id, _dir) = opened(cx, true, "chat-handoff-names-later");
    let side = |agent: &str, model: &str| Side { agent: agent.into(), model: model.into(), effort: None };
    let s = Switch::new(side("claude", "opus"), side("codex", "gpt-test-9"), None);
    assert_eq!(s.names().1.as_ref(), "gpt-test-9", "control: a model nothing reported reads as its id");
    let copy = s.clone();
    let model = serde_json::json!({ "id": "gpt-test-9", "name": "gpt-test-9", "label": "GPT Test 9", "desc": "", "context": 200000, "efforts": [], "recommended": null });
    let mut cache = seq_providers::models::Cache::default();
    cache.providers.insert("codex".into(), seq_providers::models::CacheEntry { at_ms: 0, version: None, models: vec![serde_json::from_value(model).unwrap()] });
    cache.save(&seq_providers::models::cache_path(&nova_data::seq_shell::live::data_dir())).unwrap();
    assert_eq!(copy.names().1.as_ref(), "GPT Test 9", "the reported name, on the drawn copy too");
}
