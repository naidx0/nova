//! 503-507 Ticket: a conversation you talk in (owner, Nov 5), like a coding thread beside its changes. Breadcrumb
//! "Factory / <title>", the status word and the one worker on the right. The talk: the person's words, the spec, then
//! everyone's messages and the worker's run one line a step, with the follow-up composer under it (people and the worker
//! talk there). Beside it: Merge or what it needs, its changes, Done when, and a failed check's output. Nothing here
//! sends the person away to a bare thread.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, AppContext, Div, ElementId, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window};
use nova_data::serde_json::{self, Value};
use nova_kit::controls::{card, card_header, fade_listener, hover_mix, hover_state, mix, row_fade_listener, shimmer_text, slot_out, Button, Composer, ComposerConfig, ComposerEvent};
use nova_kit::typeface::{label, styled, Role};
use nova_kit::{u, ActiveTheme, Theme};
use nova_kit::units::{sp_5, sp_6, sp_8};
use nova_shell::HeaderTitle;

use super::data::{CheckState, Line, Msg, Ticket, Worker};
use super::{update, FactoryState};
use crate::pages::home::ui::{at_right, at_x, card_head, glyph, model_glyph, row, status_icon, target, Tick, Who, ROW};
use crate::pages::Page;

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const MSG_HEAD_H: f32 = 18.;
const RUN_STEP_H: f32 = 32.;
const RUN_TOOK_H: f32 = 20.;
const OUT_PAD_X: f32 = 14.;
/// A line of output: code 13/20 (BRAND 5).
const OUT_LINE_H: f32 = 20.;
const TICKET_FOOT_PAD_B: f32 = 16.;
const THREAD_PAD_T: f32 = 28.;
const SIDE_PAD: f32 = 16.;


fn tick(s: CheckState) -> Tick {
    match s {
        CheckState::Passed => Tick::Passed,
        CheckState::Running => Tick::Running,
        CheckState::Waiting => Tick::Waiting,
        CheckState::Failed => Tick::Failed,
    }
}

fn word(s: CheckState) -> &'static str {
    match s {
        CheckState::Passed => "Passed",
        CheckState::Running => "Running",
        CheckState::Waiting => "Waiting",
        CheckState::Failed => "Failed",
    }
}

/// Wrapping text with a fixed line pitch.
fn para(text: impl Into<SharedString>, role: Role, color: gpui::Hsla, pitch: f32) -> Div {
    styled(role, color).whitespace_normal().line_height(u(pitch)).child(text.into())
}

/// A model's chip icon: its provider's logo, also for names the catalog does not list ("gpt-6-luna
/// high"); empty when no provider matches.
fn model_icon(model: &str) -> &'static str {
    super::data::provider_of(model).map(|p| p.icon()).or_else(|| nova_kit::catalog::model_icon(model)).unwrap_or("")
}

/// The ticket's conversation column, like a coding thread beside its changes (owner pick).
const TALK: f32 = 640.0;
/// The narrowest talk that keeps the side panel beside it, and the talk's side gutters.
const TALK_MIN: f32 = 420.0;
const TALK_GUTTER: f32 = 24.0;
/// The changes and checks beside it.
const SIDE: f32 = 360.0;
// A note's text starts under its speaker, past the 28 px face and its gap.
const TEXT_X: f32 = 42.0;
// The scroll pad between the talk's last line and the composer under it.
const COMPOSER_CLEAR: f32 = 24.0;

/// A message's face: a plain model's own provider logo when the worker wrote it, else the person or Pilot.
fn face(who: &Who, worker: &Worker, t: &Theme) -> AnyElement {
    match worker {
        Worker::Model(m) if *who == worker.who() => model_glyph(m, 24., t),
        _ => who.glyph(28., t),
    }
}

/// One message of the ticket's thread: face, name, time or tag, then the text.
fn message(who: &Who, at: &str, text: SharedString, tag: Option<&str>, tk: &Ticket, first: bool, t: &Theme) -> Div {
    let mut head = div().h(u(MSG_HEAD_H)).flex().items_center().gap(u(10.)).child(label(who.name(), Role::NAME, t.text1));
    if !at.is_empty() {
        head = head.child(label(at.to_string(), Role::META, t.text3));
    }
    if let Some(tag) = tag {
        head = head.child(label(tag.to_string(), Role::META, t.text3));
    }
    div()
        .relative()
        .mt(u(if first { 0. } else { 24. }))
        .pl(u(TEXT_X))
        .child(div().absolute().left_0().top_0().size(u(28.)).flex().items_center().justify_center().child(face(who, &tk.worker, t)))
        // The name over its message on the thread's own gap (chat/peer.rs).
        .child(div().flex().flex_col().gap(u(nova_kit::controls::card::DETAIL_GAP)).child(head).child(para(text, Role::MESSAGE, t.text1, 22.)))
}

/// The worker's run inside the stream, one line a step (collapsed tool calls, owner 17:48Z).
fn run_steps(tk: &Ticket, window: &mut Window, cx: &mut App) -> Option<Div> {
    let run = tk.run.as_ref()?;
    let t = cx.theme().clone();
    let mut c = div().mt(u(12.)).pl(u(TEXT_X)).flex().flex_col().debug_selector(|| "ticket-run".into());
    for (i, st) in run.steps.iter().enumerate() {
        let text = if st.done {
            nova_kit::typeface::clip_line(label(st.text.clone(), ROW, t.text2).debug_selector(move || format!("run-step-line-{i}")), 0.).w_full().debug_selector(move || format!("run-step-clip-{i}")).into_any_element()
        } else {
            shimmer_text(st.text.clone(), ROW, t.text3, t.text1, true, window, cx).into_any_element()
        };
        let tick = if st.done { Tick::Passed } else { Tick::Running };
        c = c.child(
            div()
                .id(ElementId::Name(format!("run-step-{i}").into()))
                .debug_selector(move || format!("run-step-{i}"))
                .h(u(RUN_STEP_H))
                .flex()
                .items_center()
                .gap(u(10.))
                .child(status_icon(tick, 13., window, cx))
                .child(div().flex_1().min_w_0().child(text))
                .children(st.meta.clone().map(|m| label(m, Role::MONO_META, t.text3))),
        );
    }
    Some(c.child(div().h(u(RUN_TOOK_H)).flex().items_center().child(label(run.line(), Role::META, t.text3))))
}

/// The ticket's thread (504): the person's words, the spec, then everyone's messages and the worker's run.
fn thread(tk: &Ticket, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let mut c = div().w_full().max_w(u(TALK)).flex().flex_col().debug_selector(|| "ticket-thread".into());
    let mut first = true;
    if !tk.prompt.is_empty() {
        c = c.child(message(&tk.added_by, &tk.added, tk.prompt.clone(), None, tk, first, &t));
        first = false;
    }
    if !tk.spec.is_empty() {
        c = c.child(message(&tk.spec_by, "", tk.spec.clone(), Some("Spec"), tk, first, &t));
        first = false;
    }
    for m in &tk.conversation {
        c = c.child(message(&m.who, &m.at, m.text.clone(), None, tk, first, &t));
        first = false;
    }
    if first {
        c = c.child(message(&tk.added_by, &tk.added, tk.title.clone(), None, tk, true, &t));
    }
    c.children(run_steps(tk, window, cx))
}

fn done_when(tk: &Ticket, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let mut c = card(cx).debug_selector(|| "ticket-checks".into()).child(card_head("Done when", div().flex_none().size(u(16.)).debug_selector(|| "done-when-icon".into()).child(target(16., t.text2)).into_any_element(), None, cx));
    let n = tk.checks.len();
    for (i, ch) in tk.checks.iter().enumerate() {
        let base = row(40., i + 1 == n, &t)
            .child(at_x(14.5).child(status_icon(tick(ch.state), 14., window, cx)))
            .child(at_x(40.).child(crate::pages::home::ui::clipped(label(ch.name.clone(), ROW, t.text1), SIDE - 32. - 40. - 76.)));
        if ch.state != CheckState::Failed {
            c = c.child(base.child(at_right(14.).child(label(word(ch.state), Role::META, t.text3))));
            continue;
        }
        // A failed check rests calm; the X slots out beside its word on hover (owner, 19:57Z), never at rest.
        let id = ElementId::Name(format!("check-row-{i}").into());
        let hs = hover_state(id.clone(), window, cx);
        let x = div().debug_selector(move || format!("check-x-{i}")).child(nova_kit::icons::tick(false, 12., &t));
        let right = div().flex().items_center().gap(u(4.)).child(label(word(ch.state), Role::META, nova_kit::icons::tick_colour(false, &t))).child(slot_out(&hs, 14., x, window, cx));
        c = c.child(base.id(id).debug_selector(move || format!("check-row-{i}")).on_hover(row_fade_listener(hs)).child(at_right(10.).child(right)));
    }
    c
}

/// The files its run edited, with what each changed: read here, beside the talk.
fn changes(tk: &Ticket, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let edits: Vec<_> = tk.run.iter().flat_map(|r| r.steps.iter()).filter(|s| s.text.starts_with("Edited ")).collect();
    let count = (tk.files as usize).max(edits.len());
    let right = (count > 0).then(|| label(count.to_string(), Role::META, t.text3).into_any_element());
    let mut c = card(cx).debug_selector(|| "ticket-changes".into()).child(card_header("Changes", Some("git-branch"), right, cx));
    if edits.is_empty() && !tk.links.is_empty() {
        // A lead's ticket names its branch and commits instead of the files a run of the app's own edited.
        let n = tk.links.len();
        for (i, l) in tk.links.iter().enumerate() {
            let sel = format!("ticket-link-{i}");
            c = c.child(row(36., i + 1 == n, &t).child(at_x(14.).child(crate::pages::home::ui::clipped(label(l.clone(), Role::MONO, t.text1), SIDE - 2. * 16. - 28.).debug_selector(move || sel))));
        }
        return c;
    }
    if edits.is_empty() {
        let words = match count {
            0 => "No changes yet".to_string(),
            1 => "1 file changed".to_string(),
            n => format!("{n} files changed"),
        };
        return c.child(row(40., true, &t).child(at_x(14.).child(label(words, ROW, t.text3))));
    }
    let n = edits.len();
    for (i, st) in edits.into_iter().enumerate() {
        c = c.child(
            row(36., i + 1 == n, &t)
                .child(at_x(14.).child(label(st.text.trim_start_matches("Edited ").to_string(), Role::MONO, t.text1)))
                .children(st.meta.clone().map(|m| at_right(14.).child(label(m, Role::MONO_META, t.text3)))),
        );
    }
    c
}

fn output_card(tk: &Ticket, cx: &mut App) -> Option<Div> {
    let out = tk.output.as_ref()?;
    let t = cx.theme().clone();
    let id = tk.id;
    let fix = Button::secondary("ticket-fix", "Fix it").icon(glyph("refresh-cw", "automation")).on_click(move |_, w, cx| super::act(id, "send_back", w, cx));
    let mut body = div().pt(u(sp_5)).pb(u(sp_6)).px(u(OUT_PAD_X)).flex().flex_col().overflow_hidden();
    for l in &out.lines {
        body = body.child(styled(Role::CODE, t.text1).h(u(OUT_LINE_H)).line_height(u(nova_kit::typeface::line_of(Role::CODE))).whitespace_nowrap().child(l.clone()));
    }
    Some(card(cx).child(card_header(format!("{} output", out.check.split(' ').next().unwrap_or("Check")), Some("terminal"), Some(fix.into_any_element()), cx)).child(body))
}

/// What the ticket asks of the person, with its one action: Merge when its work is ready (507), else the store's need.
fn action_card(tk: &Ticket, cx: &mut App) -> Option<Div> {
    let t = cx.theme().clone();
    let id = tk.id;
    let failed = tk.checks.iter().any(|c| c.state == CheckState::Failed);
    let merge_ready = (tk.mergeable && tk.status == super::data::Status::NeedsPerson && !failed) || (tk.need.is_none() && tk.line() == Line::ApproveMerge);
    let (title, sub, button): (SharedString, SharedString, Option<Button>) = if merge_ready {
        let files = if tk.files == 1 { "1 file changed".to_string() } else { format!("{} files changed", tk.files) };
        let sub = if tk.checks.is_empty() { files } else { format!("All checks passed, {files}") };
        let merge = nova_kit::controls::card::primary("ticket-merge", "Merge").on_click(move |_, w, cx| super::act(id, "merge", w, cx));
        ("Ready to merge into main".into(), sub.into(), Some(merge))
    } else {
        let need = tk.need.as_ref()?;
        // A failed check's output card carries Send back as Fix it.
        if tk.output.is_some() && need.action.as_ref().is_some_and(|a| a.0 == "send_back") {
            return None;
        }
        let button = need.action.clone().map(|(action, text)| {
            let what: &'static str = match action.as_ref() {
                "resume" => "resume",
                "send_back" => "send_back",
                _ => "file_again",
            };
            nova_kit::controls::card::primary("ticket-need", text).on_click(move |_, w, cx| super::act(id, what, w, cx))
        });
        ("Needs you".into(), need.reason.clone(), button)
    };
    let has_button = button.is_some();
    // The kit's card language (owner 02:03Z: bring back the reference approval card): the title after its glyph, the
    // reason under it at the title's inset, then the one primary pill.
    let kc = nova_kit::controls::card::PAD;
    let glyph_at = kc + nova_kit::controls::card::GLYPH + 10.;
    Some(
        nova_kit::controls::card::frame(cx)
            .debug_selector(|| "ticket-action".into())
            .child(nova_kit::controls::card::title(Some(if merge_ready { "git-merge" } else { "alert-triangle" }), title, cx))
            .child(div().mt(u(-8.)).pl(u(glyph_at)).pr(u(kc)).child(para(sub, Role::SECONDARY, t.text2, 18.)))
            .when_some(button, |d, b| {
                d.child(nova_kit::controls::card::footer(div().flex_1().debug_selector(move || if merge_ready { "ticket-merge" } else { "ticket-need" }.into()).child(b.fill()), None))
            })
            .when(!has_button, |d| d.pb(u(TICKET_FOOT_PAD_B))),
    )
}

/// "Factory / Signup form": the parent goes back to the list.
fn breadcrumb(title: &str, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let hs = hover_state("crumb-factory", window, cx);
    let k = hover_mix(&hs, window, cx);
    let regular = Role { weight: gpui::FontWeight::NORMAL, ..Role::SECTION };
    div()
        .flex()
        .items_center()
        .child(
            div()
                .id("crumb-factory")
                .occlude()
                .cursor_pointer()
                .on_hover(fade_listener(hs))
                .on_click(|_, w, cx| update(w, cx, |s| s.back()))
                .debug_selector(|| "crumb-factory".into())
                .child(label("Mission Control", regular, mix(t.text3, t.text1, k))),
        )
        .child(label("/", regular, t.text3).mx(u(sp_8)))
        .child(nova_kit::typeface::clip_line(label(crate::pages::home::ui::one_line(title), Role::SECTION, t.text1).debug_selector(|| "ticket-title-line".into()), 520.).w_auto().max_w(u(520.)).debug_selector(|| "ticket-title-clip".into()))
        .into_any_element()
}

/// The follow-up composer: the kit's chat box, on the sample as on the person's board, whose Send is the ticket's
/// follow-up (`Api::ticket_follow_up`, the way a chat sends; nothing to send to on the sample).
struct FollowUp {
    composer: Entity<Composer>,
    _sub: Subscription,
}

fn follow_up(tk: &Ticket, window: &mut Window, cx: &mut App) -> AnyElement {
    let (id, model) = (tk.id, tk.worker.model().unwrap_or_default());
    let state = window.use_keyed_state(ElementId::Name(format!("ticket-{id}-follow-up").into()), cx, move |window, cx| {
        let config = ComposerConfig {
            placeholder: "Follow up on this ticket".into(),
            model_icon: model_icon(&model),
            model,
            mentions: Rc::default(),
            commands: Rc::default(),
        };
        let composer = cx.new(|cx| Composer::new(format!("ticket-{id}-composer"), config, cx));
        let _sub = cx.subscribe_in(&composer, window, move |_, c, ev: &ComposerEvent, window, cx| match ev {
            ComposerEvent::Send { text, .. } => send(id, text.clone(), c.downgrade(), cx),
            ComposerEvent::Stop => stop(id, cx),
            // Set a goal (the + menu) opens the goal editor on the ticket's conversation (owner: it did nothing).
            ComposerEvent::SetGoal(text) => set_goal(id, text.clone(), window, cx),
            _ => {}
        });
        FollowUp { composer, _sub }
    });
    div().w_full().max_w(u(nova_kit::units::CHAT_COLUMN)).debug_selector(|| "ticket-followup".into()).child(state.read(cx).composer.clone()).into_any_element()
}

/// Opens the goal editor for ticket `id`'s conversation (made and linked on first use), the composer's words as the goal.
pub(super) fn set_goal(id: i64, text: String, window: &mut Window, cx: &mut App) {
    let Some(b) = crate::pages::home::backend::back(cx) else { return };
    match super::real::thread(&b, id) {
        Ok(t) => {
            crate::pages::foundations::goal::open(crate::pages::foundations::goal::Target::Thread(t), text, None, window, cx);
        }
        Err(e) => crate::pages::home::backend::fail(e, cx),
    }
}

/// The ticket's conversation on the person's board, changed in place (the follow-up's words and the reply so far).
fn said(id: i64, cx: &mut App, f: impl FnOnce(&mut Vec<Msg>)) {
    if let Some(t) = cx.global_mut::<super::FactoryState>().tickets.iter_mut().find(|t| t.id == id) {
        f(&mut t.conversation);
    }
    cx.refresh_windows();
}

/// Stop (the send button while a follow-up runs): the ticket's conversation stops where it is.
fn stop(id: i64, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    if let Some(t) = api.home_call("ticket_thread", serde_json::json!({ "id": id })).ok().and_then(|v| v["thread_id"].as_i64()) {
        api.stop_agent(t, None);
    }
}

/// The tickets whose follow-up runs now. A board reload in the turn (the first follow-up makes the ticket's thread,
/// which announces a board change) keeps their conversation as the page holds it: the store may not hold the person's
/// words yet and never holds the reply so far, and a reload that dropped them left the reply alone on the page.
#[derive(Default)]
struct Following(Vec<i64>);
impl gpui::Global for Following {}

/// Whether ticket `id`'s follow-up runs now (`real::reload` keeps its conversation).
pub(super) fn following(id: i64, cx: &App) -> bool {
    cx.try_global::<Following>().is_some_and(|f| f.0.contains(&id))
}

/// Sends a follow-up on ticket `id`: the person's words show at once, the pilot's reply streams in as it is
/// written, and when the turn ends the board reads the store again, whose conversation replaces both.
pub(super) fn send(id: i64, text: String, composer: WeakEntity<Composer>, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    let now = nova_data::now_ms();
    let at = crate::pages::home::backend::stamp(now, now);
    let pilot = cx.global::<super::FactoryState>().ticket(id).map(|t| t.worker.who());
    said(id, cx, |c| c.push(Msg { who: crate::pages::home::ui::Who::me(), at: at.clone(), text: text.clone().into() }));
    cx.default_global::<Following>().0.push(id);
    let _ = composer.update(cx, |c, cx| c.set_running(true, cx));
    let (tx, rx) = nova_data::async_channel::unbounded::<Value>();
    let emit: nova_data::seq_shell::Emit = Arc::new(move |ev| tx.try_send(serde_json::to_value(&ev).unwrap_or_default()).is_ok());
    let job = nova_data::seq_shell::rt::spawn(async move { api.ticket_follow_up(id, text, nova_data::default_folder, emit).await });
    cx.spawn(async move |cx| {
        let mut reply = String::new();
        while let Ok(v) = rx.recv().await {
            if let (Some("text"), Some(d)) = (v["type"].as_str(), v["delta"].as_str()) {
                let first = reply.is_empty();
                reply.push_str(d);
                let (who, at, text) = (pilot.clone(), at.clone(), reply.clone());
                let _ = cx.update(|cx| {
                    said(id, cx, |c| {
                        let m = Msg { who: who.unwrap_or_else(crate::pages::home::ui::Who::me), at, text: text.into() };
                        match first {
                            true => c.push(m),
                            false => *c.last_mut().expect("the reply so far") = m,
                        }
                    })
                });
            }
            if matches!(v["type"].as_str(), Some("done" | "exit")) {
                break;
            }
        }
        let r = job.await.map_err(|e| e.to_string()).and_then(|r| r.map_err(|e| e.message));
        let _ = cx.update(|cx| {
            if let Err(e) = r {
                crate::pages::home::backend::fail(e, cx);
            }
            cx.default_global::<Following>().0.retain(|t| *t != id);
            super::real::reload(cx);
            let _ = composer.update(cx, |c, cx| c.set_running(false, cx));
            cx.refresh_windows();
        });
    })
    .detach();
}

pub fn page(s: &FactoryState, id: i64, window: &mut Window, cx: &mut App) -> Page {
    let t = cx.theme().clone();
    let tk = s.ticket(id).expect("caller checked").clone();
    // Beside the talk: what it asks of the person, its changes, its checks and a failed check's output.
    let mut side: Vec<AnyElement> = Vec::new();
    side.extend(action_card(&tk, cx).map(IntoElement::into_any_element));
    side.push(changes(&tk, cx).into_any_element());
    side.push(done_when(&tk, window, cx).into_any_element());
    side.extend(output_card(&tk, cx).map(IntoElement::into_any_element));
    let cards = div().p(u(SIDE_PAD)).flex().flex_col().gap(u(14.)).children(side);
    // Too narrow for the panel beside the talk: its cards head the talk instead of crushing it.
    // The root's size, not the viewport's: a shot draws a wide canvas through a smaller window.
    let body_w = nova_kit::overlays::root_size().0 - nova_kit::units::sidebar_w();
    let stacked = body_w < SIDE + TALK_MIN;
    let (head, beside) = if stacked { (Some(cards), None) } else { (None, Some(cards)) };
    let head = head.map(|c| div().w_full().max_w(u(SIDE)).debug_selector(|| "ticket-side".into()).child(c));
    let column = div().w_full().max_w(u(TALK)).flex().flex_col().children(head).child(thread(&tk, window, cx));
    // The talk: the ticket's thread with the follow-up composer under it, where people and the worker talk. The thread
    // scrolls above the box, never under it, and the box sits a chat's foot over the window's edge.
    let talk = div()
        .id("ticket-scroll")
        .debug_selector(|| "ticket-scroll".into())
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_y_scroll()
        .child(div().w_full().px(u(TALK_GUTTER)).flex().justify_center().pt(u(THREAD_PAD_T)).pb(u(COMPOSER_CLEAR)).child(column))
        // Where the talk's scrolled content ends, so a measure cuts what scrolls out at its foot (as `dm-home-end`).
        .child(div().absolute().debug_selector(|| "ticket-scroll-end".into()));
    let left = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .debug_selector(|| "ticket-talk".into())
        .child(talk)
        .child(
            div()
                .flex_none()
                .w_full()
                .px(u(TALK_GUTTER))
                .pb(u(crate::chat::view::COMPOSER_FOOT))
                .flex()
                .justify_center()
                .debug_selector(|| "ticket-composer-row".into())
                .child(follow_up(&tk, window, cx)),
        );
    let right = beside.map(|cards| {
        div()
            .id("ticket-side")
            .flex_none()
            .w(u(SIDE))
            .h_full()
            .overflow_y_scroll()
            .border_l(u(1.))
            .border_color(t.hairline)
            .debug_selector(|| "ticket-side".into())
            .child(cards)
    });
    let body = div().size_full().flex().child(left).children(right);
    let worker = super::board::worker(&tk.worker, id, 220., &t);
    let origin = tk.origin().filter(|_| !stacked).map(|o| label(o, Role::SECONDARY, t.text3).debug_selector(|| "ticket-origin".into()));
    let right = div().flex().items_center().gap(u(14.)).children(origin).child(label(tk.status_word(), Role::SECONDARY, t.text3)).child(worker);
    Page {
        title: HeaderTitle::Custom(breadcrumb(&tk.title, window, cx)),
        right: Some(right.into_any_element()),
        body: body.into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    /// Audit r3: at 1100 and 720 the talk was clipped (a 640 thread and the chat column fixed beside a 360 panel). The
    /// thread and the composer fit the talk at every width; too narrow for the panel, its cards head the talk.
    #[gpui::test]
    fn the_talk_fits_at_every_width_and_the_panel_stacks_when_narrow(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = super::super::scene(super::super::Preset::Approval);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        for (w, beside) in [(1404., true), (1100., true), (720., false)] {
            cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(864.)));
            cx.run_until_parked();
            let talk = cx.debug_bounds("ticket-talk").expect("the talk");
            for s in ["ticket-thread", "ticket-composer-row"] {
                let b = cx.debug_bounds(s).unwrap_or_else(|| panic!("{w}: {s} drawn"));
                assert!(b.left() >= talk.left() - gpui::px(0.5) && b.right() <= talk.right() + gpui::px(0.5), "{w}: {s} fits the talk: {b:?} in {talk:?}");
            }
            let side = cx.debug_bounds("ticket-side").expect("the side cards");
            assert!(side.right() <= gpui::px(w + 0.5), "{w}: the cards sit in the window: {side:?}");
            assert_eq!(side.left() >= talk.right() - gpui::px(0.5), beside, "{w}: the panel is beside the talk only when it fits: {side:?} vs {talk:?}");
        }
    }

    /// Review 14: a card's decision fills its row, never a short pill at one side of a wide card.
    #[gpui::test]
    fn merge_fills_its_card(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = super::super::scene(super::super::Preset::Approval);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let card = cx.debug_bounds("ticket-action").expect("the action card");
        let merge = cx.debug_bounds("ticket-merge").expect("Merge");
        let row = card.size.width - gpui::px(2. * nova_kit::controls::card::PAD);
        assert!((f32::from(merge.size.width) - f32::from(row)).abs() <= 1.5, "Merge fills the row: {merge:?} in {card:?}");
    }

    /// T19 (owner: "Done when needs to have the right goal icon"): the Done when head draws the kit's goal glyph, 16 px.
    #[gpui::test]
    fn done_when_draws_the_goal_icon_at_16(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = super::super::scene(super::super::Preset::Ticket);
        let (_, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        assert_eq!(crate::pages::home::ui::GOAL_ICON, "goal");
        assert_eq!(nova_kit::icons::path("goal"), Some("icons/goal.svg"));
        let b = cx.debug_bounds("done-when-icon").expect("Done when draws its icon");
        assert!((f32::from(b.size.width) - 16.).abs() < 0.5 && (f32::from(b.size.height) - 16.).abs() < 0.5, "{b:?}");
    }

    /// T31 (owner: "it says sent from bank ... it should be attached to a human"): the ticket's header names who asked
    /// and the Pilot that planned it, and its board card says who asked.
    #[gpui::test]
    fn the_ticket_header_and_card_name_who_asked_and_who_planned(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = super::super::scene(super::super::Preset::Ticket);
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let tk = cx.update(|_, cx| super::super::state(cx).ticket(super::super::data::SIGNUP_FORM).unwrap().clone());
        let me = crate::pages::home::ui::Who::me().name();
        assert_eq!(tk.origin(), Some(format!("Asked by {me}, planned by Lead")));
        assert!(cx.debug_bounds("ticket-origin").is_some(), "the header says who asked");
        cx.update(|_, cx| cx.global_mut::<super::super::FactoryState>().view = super::super::View::Board);
        nova.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        let id = super::super::data::SIGNUP_FORM;
        assert!(cx.debug_bounds(Box::leak(format!("ticket-asked-{id}").into_boxed_str())).is_some(), "the card says who asked");
    }

    /// Walk r6, gap 5 (AU: "a second chat box, with a mic, still ships on real pages"; DECISIONS: "One box on every chat
    /// surface", "No mic"): the ticket's talk ends in the kit's chat box on the sample as on the person's data, never
    /// a drawn one-row box with a mic.
    #[gpui::test]
    fn the_ticket_talks_in_the_kit_chat_box(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::init);
        let route = super::super::scene(super::super::Preset::Ticket);
        let (_, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        let id = match cx.update(|_, cx| super::super::state(cx).view) {
            super::super::View::Ticket(id) => id,
            v => panic!("control: the scene shows a ticket, not {v:?}"),
        };
        let sel = |part: &str| -> &'static str { Box::leak(format!("ticket-{id}-composer-{part}").into_boxed_str()) };
        assert!(cx.debug_bounds("ticket-followup").is_some(), "the working box the person's data draws");
        assert!(cx.debug_bounds(sel("box")).is_some(), "the kit's chat box");
        assert!(cx.debug_bounds(sel("mic")).is_none(), "no mic");
    }

    #[gpui::test]
    fn ticket_labels_clip_at_the_ink_band(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = super::super::scene(super::super::Preset::Ticket);
        let (_, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        for (clip, line) in [("run-step-clip-0", "run-step-line-0"), ("ticket-title-clip", "ticket-title-line")] {
            let clip = cx.debug_bounds(clip).expect("clip drawn");
            let line = cx.debug_bounds(line).expect("line drawn");
            assert!(clip.size.height >= line.size.height + gpui::px(2. * nova_kit::typeface::INK_OVERHANG));
        }
    }

    use gpui::{Modifiers, TestAppContext};
    use nova_data::serde_json::json;
    use nova_shell::{Chrome, Route};

    use super::super::{real, state};
    use crate::pages::home::backend::back;

    /// The ticket page's composer on a throwaway store with the fake CLI: the person's words show at once, the pilot's
    /// reply streams into the conversation while the turn runs, and the store's conversation is what stays.
    #[gpui::test]
    fn a_follow_up_runs_in_the_tickets_conversation_and_its_reply_streams_in(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("ticket-follow-up"), cx);
        });
        let b = cx.update(|cx| back(cx).unwrap());
        let repo = std::env::temp_dir().join(format!("nova-ticket-follow-up-{}", std::process::id()));
        std::fs::create_dir_all(&repo).unwrap();
        let id = b.call("ticket_create", json!({ "title": "Signup form", "agent": "claude" })).unwrap()["id"].as_i64().unwrap();
        {
            use nova_data::sequence_core::tickets::Link;
            b.api.store.lock().unwrap().link_ticket(id, &Link::new("repo", &repo.to_string_lossy())).unwrap();
        }
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Factory, Chrome::Mac));
        cx.update(|_, cx| {
            state(cx);
            real::open(&b, id, cx);
            cx.refresh_windows();
        });
        cx.run_until_parked();
        let at = cx.debug_bounds("ticket-followup").expect("the working composer is drawn");
        // Every reply the board held, one per change (each streamed piece is one), so the test sees the stream itself
        // instead of hoping a 25 ms look lands inside the 1.2 s it lasts (ticket 944: under load the looks missed it).
        let shown = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let _watch = cx.update(|_, cx| {
            let shown = shown.clone();
            cx.observe_global::<super::super::FactoryState>(move |cx| {
                if let Some(m) = cx.global::<super::super::FactoryState>().ticket(id).and_then(|t| t.conversation.get(1)) {
                    shown.borrow_mut().push(m.text.to_string());
                }
            })
        });
        cx.simulate_click(at.center(), Modifiers::none());
        cx.simulate_input("STREAM 30 40");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let said = |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| state(cx).ticket(id).unwrap().conversation.iter().map(|m| (m.who.name().to_string(), m.text.to_string())).collect::<Vec<_>>());
        assert_eq!(said(cx).first().map(|m| m.1.as_str()), Some("STREAM 30 40"), "the person's words show at once");

        let mut done = false;
        // wait: until the event (the reply streams, then the turn ends); 60 s only bounds a hang on a loaded machine.
        // The turn's end is the store's thread leaving "running" AND the page holding the reply the store kept: the store
        // flips before the last streamed chunks (sent from the runtime's thread) and the board's reload reach the page,
        // so under gate load a look at the store's flip alone read the reply without its end (issue 1252).
        let by = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let mut last = (false, None::<String>);
        while std::time::Instant::now() < by {
            cx.run_until_parked();
            let now = said(cx);
            let thread = cx.update(|_, cx| state(cx).ticket(id).unwrap().thread);
            let running = thread.is_some_and(|t| b.api.store.lock().unwrap().thread(t).unwrap().unwrap().status == "running");
            let kept = (!running && thread.is_some()).then(|| b.api.ticket_activity(id).unwrap().conversation.get(1).map(|m| m.text.clone())).flatten();
            last = (running, kept.clone());
            if now.len() == 2 && now[1].1.len() > 100 && kept.as_deref() == Some(now[1].1.as_str()) {
                done = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(done, "the turn ended with the reply in the conversation: page {:?}, still running {}, kept {:?}", said(cx), last.0, last.1);
        let fin = said(cx)[1].1.clone();
        let partial = shown.borrow().iter().any(|r| !r.is_empty() && r.len() < fin.len() && fin.starts_with(r.as_str()));
        assert!(partial, "the reply showed while the pilot was still writing it: {:?}", shown.borrow());
        let tid = cx.update(|_, cx| state(cx).ticket(id).unwrap().thread).unwrap();
        let a = b.api.ticket_activity(id).unwrap();
        assert_eq!(a.thread_id, Some(tid), "the follow-up made the ticket's conversation and linked it");
        let stored: Vec<(bool, String)> = a.conversation.iter().map(|m| (m.person, m.text.clone())).collect();
        assert_eq!(stored.len(), 2);
        assert_eq!(stored[0], (true, "STREAM 30 40".to_string()));
        assert_eq!(said(cx)[1].1, stored[1].1, "the page shows what the store kept");
        let th = b.api.store.lock().unwrap().thread(tid).unwrap().unwrap();
        assert_eq!(th.project.as_deref().map(std::path::Path::new).map(|p| p.canonicalize().unwrap()), Some(repo.canonicalize().unwrap()), "it ran in the ticket's repository");
        let _ = std::fs::remove_dir_all(&repo);
    }

    /// Stop while the reply streams: the send button of the running composer ends the turn where it is.
    #[gpui::test]
    fn stop_ends_a_running_follow_up(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("ticket-follow-up-stop"), cx);
        });
        let b = cx.update(|cx| back(cx).unwrap());
        let repo = std::env::temp_dir().join(format!("nova-ticket-stop-{}", std::process::id()));
        std::fs::create_dir_all(&repo).unwrap();
        let id = b.call("ticket_create", json!({ "title": "Signup form", "agent": "claude" })).unwrap()["id"].as_i64().unwrap();
        {
            use nova_data::sequence_core::tickets::Link;
            b.api.store.lock().unwrap().link_ticket(id, &Link::new("repo", &repo.to_string_lossy())).unwrap();
        }
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Factory, Chrome::Mac));
        cx.update(|_, cx| {
            state(cx);
            real::open(&b, id, cx);
            cx.refresh_windows();
        });
        cx.run_until_parked();
        let at = cx.debug_bounds("ticket-followup").expect("the working composer is drawn");
        cx.simulate_click(at.center(), Modifiers::none());
        // 4000 pieces 50 ms apart: 200 seconds unless stopped.
        cx.simulate_input("STREAM 4000 50");
        cx.simulate_keystrokes("enter");
        let started = std::time::Instant::now();
        // The ticket's thread is made when the turn starts; until then there is none, so nothing runs yet (ticket 857:
        // under load the first look came before it and the unwrap panicked).
        let running = |cx: &mut gpui::VisualTestContext| {
            let Some(thread) = b.api.home_call("ticket_thread", json!({ "id": id })).unwrap()["thread_id"].as_i64() else {
                return false;
            };
            let replied = cx.update(|_, cx| state(cx).ticket(id).unwrap().conversation.len() == 2);
            replied && b.api.store.lock().unwrap().thread(thread).unwrap().unwrap().status == "running"
        };
        // wait: until the event (the reply streams, then the turn ends); 60 s only bounds a hang on a loaded machine.
        let until = |cx: &mut gpui::VisualTestContext, want: bool| {
            let by = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while running(cx) != want && std::time::Instant::now() < by {
                cx.run_until_parked();
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        };
        until(cx, true);
        let seen = |cx: &mut gpui::VisualTestContext| {
            let thread = b.api.home_call("ticket_thread", json!({ "id": id })).unwrap()["thread_id"].as_i64();
            let status = thread.and_then(|t| b.api.store.lock().unwrap().thread(t).unwrap()).map(|t| t.status);
            let said = cx.update(|_, cx| state(cx).ticket(id).unwrap().conversation.iter().map(|m| m.text.chars().take(40).collect::<String>()).collect::<Vec<_>>());
            format!("after {:?}: thread {thread:?} {status:?}, the page says {said:?}", started.elapsed())
        };
        assert!(running(cx), "the reply is streaming: {}", seen(cx));
        // The empty composer's send button is Stop while the turn runs.
        cx.simulate_click(at.center(), Modifiers::none());
        cx.simulate_keystrokes("enter");
        until(cx, false);
        assert!(!running(cx), "Stop ended the turn");
        // wait: far under the 200 s reply, with room for a loaded machine's start and stop.
        assert!(started.elapsed() < std::time::Duration::from_secs(150), "well before the reply would have finished");
        let _ = std::fs::remove_dir_all(&repo);
    }
}
