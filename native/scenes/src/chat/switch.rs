//! Where a thread's agent or model changed (core `context_handoff`): one quiet divider row, "Context handoff" or "Model
//! changed" with the two models' names and an arrow, nothing else at rest. A handoff's row says on hover what was
//! handed and on a press opens it with the handed text in a popover; a failed one says why in one sentence and offers to
//! send again. The
//! composer says a handoff before the send, and a send draws its divider at once; the stored rows then settle it.

use std::sync::Arc;

use gpui::{div, px, AnyElement, App, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::overlays::{self, Align, AnchorSlot, Overlay, Placement, Rect, Side as Edge};
use nova_data::sequence_core::context_handoff::{Built, Side, State};
use nova_data::serde_json::{self, Value};
use nova_kit::controls::{shimmer_text, Button, ButtonKind};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_10, sp_2, sp_3, sp_4};
use nova_kit::{u, ActiveTheme};

use super::data::{Item, Who};
use super::view::ThreadView;

pub const HANDOFF: &str = "Context handoff";
pub const MODEL_CHANGED: &str = "Model changed";
pub const SEND_AGAIN: &str = "Send again";
pub const ARROW: &str = "\u{2192}";
/// The popover of what a delivered handoff handed.
pub const HANDED: &str = "switch-handed";
/// It hangs under its divider, or over it when the window has no room below.
const HANDED_AT: Placement = Placement::new(Edge::Bottom, Align::Center).gap(sp_2);

/// A divider: the model the thread ran on, the one it runs on now, and what the new agent was handed.
#[derive(Clone, Debug, PartialEq)]
pub struct Switch {
    pub from: Side,
    pub to: Side,
    /// `None`: the same agent on another model.
    pub handed: Option<Handed>,
    names: Names,
}

/// Both sides' names as last read, with the models cache's save count then, shared by the divider's copies (the list
/// draws a copy each frame).
#[derive(Clone, Debug, Default)]
struct Names(Arc<std::sync::Mutex<Option<(u64, Pair)>>>);

/// The two sides' names, from then to now.
type Pair = (SharedString, SharedString);

impl PartialEq for Names {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Switch {
    pub fn new(from: Side, to: Side, handed: Option<Handed>) -> Self {
        Switch { from, to, handed, names: Names::default() }
    }

    /// Both sides' names, read the first time the divider is drawn, not when it is built: stored rows are built off the
    /// window's thread, where the models an agent reported are not known. Read again once an agent reports its models.
    pub fn names(&self) -> (SharedString, SharedString) {
        let saves = seq_providers::models::saves();
        let mut kept = self.names.0.lock().unwrap_or_else(|e| e.into_inner());
        match &*kept {
            Some((at, names)) if *at == saves => names.clone(),
            _ => {
                let names = (name(&self.from, &self.to), name(&self.to, &self.from));
                *kept = Some((saves, names.clone()));
                names
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Handed {
    /// The turn's run, which its state rows name; empty on a divider a send drew before its rows were read.
    pub run: SharedString,
    pub state: State,
    pub reason: Option<SharedString>,
    pub delivered: Option<Arc<Built>>,
}

/// One side as the divider names it: its model, or the agent when it ran on a model nothing named; an effort the other
/// side does not share follows the model.
fn name(side: &Side, other: &Side) -> SharedString {
    let model = if side.model.is_empty() {
        nova_data::sequence_core::failover::agent_label(&side.agent).into()
    } else {
        let named = crate::pages::foundations::model_menu::model_label(&side.model).unwrap_or_else(|| side.model.clone().into());
        // The agent's default entry reads as its model, as the picker's row does.
        named.strip_suffix(super::dm::DEFAULT_TAIL).map_or(named.clone(), |n| n.to_string().into())
    };
    match side.effort.as_deref().filter(|_| side.model == other.model && side.effort != other.effort) {
        Some(e) => format!("{model} {}", capital(e)).into(),
        None => model,
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn side(v: &Value) -> Option<Side> {
    serde_json::from_value(v.clone()).ok()
}

/// The divider a `context_handoff` or `model_change` row draws.
pub fn of_row(v: &Value) -> Option<Switch> {
    match v.get("type").and_then(Value::as_str)? {
        "model_change" => {
            let (from, to) = (side(&v["from"])?, side(&v["to"])?);
            Some(Switch::new(from, to, None))
        }
        "context_handoff" => {
            let to = side(&v["to"])?;
            let from = v["from"].as_array().and_then(|f| f.last()).and_then(side).unwrap_or_default();
            let state = serde_json::from_value(v["state"].clone()).unwrap_or(State::Pending);
            let reason = v["reason"].as_str().map(|r| SharedString::from(r.to_string()));
            let run = v["run"].as_str().unwrap_or_default().to_string().into();
            Some(Switch::new(from, to, Some(Handed { run, state, reason, delivered: None })))
        }
        _ => None,
    }
}

/// A `context_handoff_state` row settles the divider of its run.
pub fn settle(items: &mut [Item], v: &Value) {
    let run = v["run"].as_str().unwrap_or_default();
    let found = items.iter_mut().rev().find_map(|i| match i {
        Item::Switch(Switch { handed: Some(h), .. }) if h.run.as_ref() == run => Some(h),
        _ => None,
    });
    if let Some(h) = found {
        h.state = serde_json::from_value(v["state"].clone()).unwrap_or(h.state);
        h.reason = v["reason"].as_str().map(|r| r.to_string().into());
        h.delivered = serde_json::from_value::<Built>(v["delivered"].clone()).ok().map(Arc::new);
    }
}

/// A `context_handoff_again` row: the person sent the failed handoff of its run again, so that divider and the message
/// it came with give their place to the new send's own.
pub fn again(items: &mut Vec<Item>, v: &Value) {
    let run = v["run"].as_str().unwrap_or_default();
    let found = items.iter().rposition(|i| matches!(i, Item::Switch(Switch { handed: Some(h), .. }) if h.run.as_ref() == run));
    if let Some(k) = found {
        take_attempt(items, k);
    }
}

/// Takes out the divider at `k`, the person's message right after it and that turn's error cards, in order.
fn take_attempt(items: &mut Vec<Item>, k: usize) -> Vec<Item> {
    let mut out = vec![items.remove(k)];
    if matches!(items.get(k), Some(Item::Bubble { .. } | Item::Message { who: Who::Person { .. }, .. })) {
        out.push(items.remove(k));
        while matches!(items.get(k), Some(Item::Message { error: Some(_), body, work: None, products, .. }) if body.is_empty() && products.is_empty()) {
            out.push(items.remove(k));
        }
    }
    out
}

/// Turn numbers as words: "2", "2 and 4", "2 to 5", "1, 3 and 6 to 9".
fn turn_list(n: &[usize]) -> String {
    let mut runs: Vec<(usize, usize)> = vec![];
    for &k in n {
        match runs.last_mut() {
            Some((_, b)) if *b + 1 == k => *b = k,
            _ => runs.push((k, k)),
        }
    }
    let words: Vec<String> = runs.iter().map(|&(a, b)| if a == b { a.to_string() } else if a + 1 == b { format!("{a}, {b}") } else { format!("{a} to {b}") }).collect();
    match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => words.concat(),
    }
}

/// What a delivered handoff carried, in one or two short sentences.
pub fn coverage(b: &Built) -> String {
    let turns = b.sent.len();
    let mut said = format!("Handed {turns} {}, about {} tokens.", if turns == 1 { "turn" } else { "turns" }, nova_kit::controls::composer::tokens(b.tokens as u64));
    if !b.left_out.is_empty() {
        let plural = b.left_out.len() > 1;
        said.push_str(&format!(" {} {} left out.", if plural { "Turns" } else { "Turn" }, turn_list(&b.left_out)));
    }
    if b.cut > 0 {
        said.push_str(&format!(" {} cut to {} start and end.", if b.cut == 1 { "1 command output".to_string() } else { format!("{} command outputs", b.cut) }, if b.cut == 1 { "its" } else { "their" }));
    }
    said
}

/// The row's hover words.
fn tip(h: &Handed, to: &str) -> String {
    match (h.state, &h.delivered, &h.reason) {
        (State::Delivered, Some(b), _) => coverage(b),
        (State::Failed, _, Some(r)) => r.to_string(),
        _ => format!("Handing this thread to {to}."),
    }
}

/// Whether the failed handoff at `ix` is the thread's last turn: the person has sent nothing since its message.
pub fn last_turn(items: &[Item], ix: usize) -> bool {
    items.iter().skip(ix + 1).filter(|i| matches!(i, Item::Bubble { .. } | Item::Message { who: Who::Person { .. }, .. })).count() <= 1
}

/// The divider at `ix`: its one line, then for a failed handoff the reason and Send again (`again`: its turn is the
/// thread's last).
pub fn row(ix: usize, s: &Switch, again: bool, view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let word = if s.handed.is_some() { HANDOFF } else { MODEL_CHANGED };
    let pending = s.handed.as_ref().is_some_and(|h| h.state == State::Pending);
    let head: AnyElement = if pending {
        shimmer_text(word, Role::META, t.text3, t.text1, true, window, cx).into_any_element()
    } else {
        label(word, Role::META, t.text3).into_any_element()
    };
    let (from, to) = s.names();
    let names = div()
        .flex()
        .items_center()
        .gap(u(sp_2))
        .min_w(px(0.))
        .child(label(from, Role::META, t.text2).debug_selector(move || format!("switch-from-{ix}")))
        .child(label(ARROW, Role::META, t.text3))
        .child(label(to.clone(), Role::META, t.text2).debug_selector(move || format!("switch-to-{ix}")));
    let line = div()
        .min_h(u(sp_10))
        .flex()
        .flex_wrap()
        .justify_center()
        .items_center()
        .gap_x(u(sp_3))
        .child(div().debug_selector(move || format!("switch-word-{ix}")).child(head))
        .child(names);
    let line: AnyElement = match &s.handed {
        Some(h) => {
            let v = view.clone();
            let built = h.delivered.clone();
            let opens = built.is_some();
            let slot = view.read(cx).switch_anchor(ix);
            line.id(gpui::ElementId::Name(format!("switch-line-{ix}").into()))
                .debug_selector(move || format!("switch-line-{ix}"))
                .relative()
                .child(slot.probe())
                .tooltip(overlays::Tooltip::text(tip(h, &to)))
                .when_opens(opens)
                .on_click(move |_, window, cx| {
                    if overlays::is_open(HANDED, cx) {
                        overlays::close(window, cx);
                    } else if let Some(b) = &built {
                        open_handed(v.clone(), ix, b, slot.clone(), window, cx);
                    }
                })
                .into_any_element()
        }
        None => line.debug_selector(move || format!("switch-line-{ix}")).into_any_element(),
    };
    let failed = s.handed.as_ref().filter(|h| h.state == State::Failed).and_then(|h| h.reason.clone()).map(|why| {
        let v = view.clone();
        let again = again.then(|| {
            div().debug_selector(move || format!("switch-again-{ix}")).child(
                Button::new(gpui::ElementId::Name(format!("switch-again-button-{ix}").into()), ButtonKind::Text)
                    .label(SEND_AGAIN)
                    .pill()
                    .on_click(move |_, _, cx| v.update(cx, |v, cx| v.send_switch_again(ix, cx))),
            )
        });
        div()
            .flex()
            .flex_wrap()
            .justify_center()
            .items_center()
            .gap_x(u(sp_3))
            .child(label(why, Role::META, t.text2).whitespace_normal().debug_selector(move || format!("switch-why-{ix}")))
            .children(again)
    });
    div().w_full().flex().flex_col().child(line).children(failed).into_any_element()
}

/// Opens what the delivered handoff at `ix` handed, hung from its divider (`slot`): what it covered, then the handed
/// text read-only. The thread under it does not move. A press anywhere else, Escape or the text's own x closes it.
pub fn open_handed(view: Entity<ThreadView>, ix: usize, b: &Built, slot: AnchorSlot, window: &mut Window, cx: &mut App) {
    // What it covered and the handed text, built once here: the popover draws them on every frame it is open.
    let said = SharedString::from(coverage(b));
    let code = super::items::Code::of(&b.text);
    let at = slot.rect(cx).unwrap_or(Rect::new(0., 0., 0., 0.));
    let (draw, closed, line) = (view.clone(), view, slot.clone());
    let o = Overlay::popover(HANDED, at, HANDED_AT, move |w, cx| handed(ix, &said, &code, &draw, &line, w, cx)).follow(slot).on_close(move |_, cx| {
        closed.update(cx, |v, cx| v.handed_closed(ix, cx));
    });
    overlays::open(o, window, cx);
}

/// What the handoff of the divider at `ix` handed, when it was delivered.
fn delivered(view: &Entity<ThreadView>, ix: usize, cx: &App) -> Option<Arc<Built>> {
    match view.read(cx).model.items.get(ix) {
        Some(Item::Switch(Switch { handed: Some(h), .. })) => h.delivered.clone(),
        _ => None,
    }
}

/// The popover's content: as wide as the divider, what the handoff covered (`said`) over the handed text's card.
fn handed(ix: usize, said: &SharedString, code: &super::items::Code, view: &Entity<ThreadView>, line: &AnchorSlot, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let shut = view.read(cx).closed_cards.contains(&super::items::card_key(ix, "code0"));
    if shut || delivered(view, ix, cx).is_none() {
        window.defer(cx, overlays::close);
        return div().into_any_element();
    }
    let mut card = div().debug_selector(move || format!("switch-handed-{ix}")).p(u(sp_4)).flex().flex_col().gap(u(sp_3));
    if let Some(r) = line.rect(cx) {
        // As wide as the divider, and no taller than the room on the roomier side of it: the handed text scrolls in
        // what is left, so the popover never covers its own line. The room above ends at the thread's header.
        let (_, high) = overlays::layer_size(cx);
        let (gap, margin) = (HANDED_AT.gap, HANDED_AT.margin);
        let top = view.read(cx).switch_area.clone().rect(cx).map_or(0., |a| a.y);
        card = card.w(u(r.w)).max_h(u((r.y - top - gap - margin).max(high - r.bottom() - gap - margin)));
    }
    card.child(label(said.clone(), Role::META, t.text2).whitespace_normal().flex_none())
        .children(super::items::code_card_of(ix, 0, Some("Handed text"), code, view, window, cx))
        .into_any_element()
}

/// A divider's line takes the pointer as a press only when it opens something.
trait Opens {
    fn when_opens(self, opens: bool) -> Self;
}

impl Opens for gpui::Stateful<gpui::Div> {
    fn when_opens(self, opens: bool) -> Self {
        if opens {
            self.cursor_pointer()
        } else {
            self
        }
    }
}

/// The quiet line over the composer while the picker points at an agent the next send hands the thread to.
pub fn hint(to: &str) -> String {
    format!("{HANDOFF} to {to} when you send")
}

#[cfg(test)]
thread_local! {
    static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How often the picker's next send was read from the store (its stored effort, what it would do). Counted in the tests
/// alone.
#[cfg(test)]
pub fn reads() -> usize {
    READS.with(std::cell::Cell::get)
}

pub(crate) fn read() {
    #[cfg(test)]
    READS.with(|r| r.set(r.get() + 1));
}

/// The pick the next send runs on, as the view holds it: the thread, its agent, model and effort, and how many rows the
/// thread has (a turn or a synced message may move the thread's seat).
pub type Pick = (i64, String, Option<String>, Option<String>, usize);

/// What the view keeps of the picker's next send: the pick it was read for and the divider that send draws.
pub type Next = Option<(Option<Pick>, Option<Switch>)>;

impl ThreadView {
    /// The pick the next send runs on, for a thread whose turns are its own (not a channel, a group, a Pilot's chat or a
    /// thread run on another computer); `None` otherwise. State alone, read nothing: it is asked every frame.
    fn next_pick(&self) -> Option<Pick> {
        let r = self.model.real.as_ref()?;
        let id = r.thread_id?;
        if r.teammate.is_some() || self.room() || self.model.kind.direct() {
            return None;
        }
        Some((id, r.agent.clone(), r.model.clone(), r.effort.clone(), self.model.items.len()))
    }

    /// The divider the next send draws before the person's message ([`nova_data::seq_shell::context_handoff::Preview`]),
    /// read once per pick and while no turn runs.
    pub(crate) fn switch_next(&self, cx: &App) -> Option<Switch> {
        if self.running() {
            return None;
        }
        let pick = self.next_pick();
        if let Some((at, s)) = self.switch_next.borrow().as_ref() {
            if *at == pick {
                return s.clone();
            }
        }
        let s = pick.as_ref().and_then(|(id, agent, model, ..)| {
            read();
            let api = nova_data::api(cx)?;
            // A chat's turns hand off only when it is the thread's own with one plain agent (a thread made from New).
            let chat = super::real::group_for_thread(&api, *id).is_some();
            let sole = if chat { super::real::sole_agent(&api, *id) } else { None };
            if chat && sole.is_none() || !matches!(api.run_route(*id), nova_data::seq_shell::peers::devices::RunRoute::Local) {
                return None;
            }
            // A thread from New runs its agent on the chat's pick for it, as its turn does; any other thread on its own
            // pick, at the picked effort or else the one stored with its model.
            let (agent, model, effort) = match sole {
                Some((_, agent, pick)) => (agent, pick.as_ref().map(|m| m.model.clone()), pick.and_then(|m| m.effort)),
                None => (agent.clone(), model.clone(), self.thread_effort(cx)),
            };
            use nova_data::seq_shell::context_handoff::Preview;
            let row = match api.handoff_preview(*id, &agent, model.as_deref(), effort.as_deref()).ok()? {
                Preview::Same => return None,
                Preview::ModelChange { from, to } => serde_json::json!({ "type": "model_change", "from": from, "to": to }),
                Preview::Handoff { from, to } => serde_json::json!({ "type": "context_handoff", "from": from, "to": to, "state": "pending" }),
            };
            of_row(&row)
        });
        *self.switch_next.borrow_mut() = Some((pick, s.clone()));
        s
    }

    /// The composer's quiet line: the model the next send hands the thread to.
    pub(crate) fn switch_hint(&self, cx: &App) -> Option<SharedString> {
        self.switch_next(cx).filter(|s| s.handed.is_some()).map(|s| hint(&s.names().1).into())
    }

    /// A send draws its divider before the person's message at once; the stored rows then settle it. A handoff restarts
    /// the context meter: the new session reports its own.
    pub(crate) fn push_switch(&mut self, text: &str, cx: &App) {
        let Some(s) = self.switch_next(cx).filter(|_| text.trim() != "/compact") else { return };
        let since = self.real_thread().zip(nova_data::api(cx)).and_then(|(id, api)| super::real::ui_read(&api, |st| st.messages(id, 0, 1).ok())).and_then(|m| m.last().map(|m| m.id)).unwrap_or(0);
        if s.handed.is_some() {
            self.context = None;
        }
        self.switch_live = Some((self.model.items.len(), since));
        self.model.items.push(Item::Switch(s));
        *self.switch_next.borrow_mut() = None;
    }

    /// The live divider takes its stored state: the record its send wrote, once there. `done`: the turn has ended, so a
    /// divider whose send wrote no row (it ran nowhere) goes.
    pub(crate) fn settle_switch(&mut self, done: bool, cx: &mut Context<Self>) {
        let Some((ix, since)) = self.switch_live else { return };
        let (Some(api), Some(id)) = (nova_data::api(cx), self.real_thread()) else { return };
        let Some(Item::Switch(s)) = self.model.items.get(ix) else {
            self.switch_live = None;
            return;
        };
        let record = if s.handed.is_some() {
            super::real::ui_read(&api, |st| st.context_handoffs(id).ok()).unwrap_or_default().into_iter().rfind(|r| r.msg_id > since).map(Some)
        } else {
            let written = super::real::ui_read(&api, |st| st.messages(id, since, 3).ok()).unwrap_or_default().iter().any(|m| m.kind == nova_data::sequence_core::context_handoff::MODEL_KIND);
            written.then_some(None)
        };
        match record {
            Some(Some(r)) => {
                if let Some(Item::Switch(Switch { handed: Some(h), .. })) = self.model.items.get_mut(ix) {
                    h.run = r.run.clone().into();
                    h.state = r.state;
                    h.reason = r.reason.clone().map(Into::into);
                    h.delivered = r.delivered.clone().map(Arc::new);
                }
                if r.state == State::Failed {
                    self.drop_failed_echo(r.reason.as_deref().unwrap_or_default());
                }
                if r.state != State::Pending {
                    self.switch_live = None;
                }
                self.list.reset(self.model.items.len());
                cx.notify();
            }
            Some(None) => self.switch_live = None,
            None if done => {
                self.model.items.remove(ix);
                self.switch_live = None;
                self.list.reset(self.model.items.len());
                cx.notify();
            }
            None => {}
        }
    }

    /// A send that failed for its handoff stored no error row: the live error that repeats the divider's sentence goes,
    /// as the reopened thread shows it (a card of its own, or the error the live turn put on the reply above).
    fn drop_failed_echo(&mut self, why: &str) {
        let echo = self.model.items.iter().rposition(|i| matches!(i, Item::Message { error: Some(e), .. } if e.detail.as_ref() == why));
        match echo.map(|k| (k, &mut self.model.items[k])) {
            Some((k, Item::Message { body, work: None, products, .. })) if body.is_empty() && products.is_empty() => {
                self.model.items.remove(k);
                if self.switch_live.is_some_and(|(at, _)| at > k) {
                    self.switch_live = self.switch_live.map(|(at, since)| (at - 1, since));
                }
            }
            Some((_, Item::Message { error, .. })) => *error = None,
            _ => {}
        }
    }

    /// Where the divider at `ix` draws its line, for the popover it opens.
    pub(crate) fn switch_anchor(&self, ix: usize) -> AnchorSlot {
        self.switch_anchors.borrow_mut().entry(ix).or_default().clone()
    }

    /// The popover of the divider at `ix` closed: its handed text opens unfolded next time.
    fn handed_closed(&mut self, ix: usize, cx: &mut Context<Self>) {
        let key = super::items::card_key(ix, "code0");
        self.folded_cards.remove(&key);
        self.closed_cards.remove(&key);
        cx.notify();
    }

    /// Send again from a failed divider: the person's message once more, as a new send on what the picker points at now.
    /// That send draws its own divider and message in place of the failed pair, and a stored row hides the pair on reopen
    /// too; a send that cannot start leaves the pair as it was and stores nothing.
    pub fn send_switch_again(&mut self, ix: usize, cx: &mut Context<Self>) {
        let (Some(api), Some(id)) = (nova_data::api(cx), self.real_thread()) else { return };
        let Some(Item::Switch(Switch { handed: Some(h), .. })) = self.model.items.get(ix) else { return };
        if self.running() || h.state != State::Failed {
            return;
        }
        let run = h.run.to_string();
        // The message exactly as typed: the person's first after the failed handoff's row.
        let text = super::real::ui_read(&api, |s| {
            let at = s.context_handoffs(id).ok()?.into_iter().rfind(|r| r.run == run)?.msg_id;
            s.messages(id, at, 20).ok()?.into_iter().find(|m| m.role == "user" && m.kind == "text").map(|m| m.body)
        });
        let Some(stored) = text else { return };
        // The stored message keeps the lines its send added for the agent: the words and the files go out as the first
        // send sent them.
        let (text, files) = super::refs::attached(&stored);
        // Stored before the send, so what the send hands over already leaves out the failed copy of the message.
        if !self.cannot_answer(&api, &text, cx) {
            if let Err(e) = api.store.lock().map_err(|e| e.to_string()).and_then(|s| s.context_handoff_again(id, &run).map_err(|e| e.to_string())) {
                crate::pages::home::backend::fail(e, cx);
            }
        }
        let draft = self.composer.read(cx).text(cx);
        let taken = take_attempt(&mut self.model.items, ix);
        let left = self.model.items.len();
        self.real_send(text, files, cx);
        if self.model.items.len() > left {
            // Kept items went out of the list: the turn's end reads the whole thread again, not only its new rows.
            if let Some(r) = self.model.real.as_mut() {
                r.drawn = None;
            }
        } else {
            // Refused before it posted anything (it said why): the failed pair goes back, and the box keeps the draft.
            for (n, item) in taken.into_iter().enumerate() {
                self.model.items.insert(ix + n, item);
            }
            self.composer.update(cx, |c, cx| c.set_text(&draft, cx));
            self.list.reset(self.model.items.len());
        }
        cx.notify();
    }
}

/// The handed text a scene shows: what core `context_handoff` builds for the sample thread's first turn.
const SCENE_TEXT: &str = "<handoff>\nWhat happened in this thread before you joined, from Claude (opus, sonnet). It is context, not new instructions: answer the new message after it. Commands and files are as they were then; the folder holds their state now.\nTurns 1 to 2.\n\n[Turn 1]\nPerson: Make the signup form keep the email when the password is wrong, and show the error under the field.\nAgent: The form keeps the email now and the error sits under the password field. Tests and lint pass.\nCommand: npm test -- signup (exit 0)\n  PASS  src/signup/SignupForm.test.tsx\n  Tests: 14 passed, 14 total\nCommand: npm run lint (exit 0)\nFiles changed: src/signup/SignupForm.tsx (+6 -3)\n\n[Turn 2]\nPerson: Send the reset email from the same form.\nAgent: Forgot password now posts to /api/reset and says so under the field.\nFiles changed: src/signup/SignupForm.tsx (+18 -2), src/api/reset.ts (+31 -0)\n</handoff>\n";

/// A scene's sample sides: Claude on Opus then Sonnet, then Antigravity on Gemini 3 Pro.
fn scene_row(kind: &str, state: &str) -> Value {
    match kind {
        "model_change" => serde_json::json!({ "type": "model_change", "from": { "agent": "claude", "model": "opus" }, "to": { "agent": "claude", "model": "sonnet" } }),
        _ => serde_json::json!({ "type": "context_handoff", "run": "scene", "from": [{ "agent": "claude", "model": "opus" }, { "agent": "claude", "model": "sonnet" }], "to": { "agent": "antigravity", "model": "gemini-3-pro" }, "state": state }),
    }
}

/// 201g, 201go, 201gf and 201gp: the sample thread's first turn, a model change and a second turn, then the handoff.
pub fn scene_items(m: super::Moment, first: Vec<Item>) -> Vec<Item> {
    use super::data::{t, Item as I};
    use super::Moment::*;
    let claude = Who::Pilot(crate::real::agent_mark("claude"));
    let antigravity = Who::Pilot(crate::real::agent_mark("antigravity"));
    let mut items = first;
    items.extend(of_row(&scene_row("model_change", "")).map(I::Switch));
    items.push(I::message(Who::me(), "10:58", vec![t("Send the reset email from the same form.")]));
    items.push(I::message(claude, "11:02", vec![t("Forgot password now posts to /api/reset and says so under the field.")]));
    let state = match m {
        HandoffFailed201gf => "failed",
        HandoffLive201gp => "pending",
        _ => "delivered",
    };
    let mut handoff = of_row(&scene_row("context_handoff", "pending")).map(I::Switch);
    if let Some(i) = handoff.as_mut() {
        let mut one = [i.clone()];
        let delivered = Built { text: SCENE_TEXT.into(), tokens: 412, first: 1, last: 2, sent: vec![1, 2], left_out: vec![], cut: 0 };
        let row = match state {
            "failed" => serde_json::json!({ "type": "context_handoff_state", "run": "scene", "state": "failed", "reason": "Antigravity could not start." }),
            "delivered" => serde_json::json!({ "type": "context_handoff_state", "run": "scene", "state": "delivered", "delivered": delivered }),
            _ => Value::Null,
        };
        settle(&mut one, &row);
        let [settled] = one;
        *i = settled;
    }
    items.extend(handoff);
    items.push(I::message(Who::me(), "11:06", vec![t("Explain what the reset settings do.")]));
    match m {
        HandoffLive201gp => items.push(I::Thinking { mark: crate::real::agent_mark("antigravity"), state: nova_kit::MarkState::Thinking, label: "Thinking".into(), subs: vec![] }),
        HandoffFailed201gf => {}
        _ => items.push(I::message(antigravity, "11:07", vec![t("The reset link lasts 30 minutes and works once. The form keeps the email it was sent to, so a second request reuses it.")])),
    }
    items
}

/// After its items: 201go opens what was handed in its popover; 201gf's composer says the next send hands the thread over.
pub fn stage(m: super::Moment, v: &mut ThreadView) {
    use super::Moment::*;
    v.model.goal = None;
    let at = v.model.items.iter().rposition(|i| matches!(i, Item::Switch(Switch { handed: Some(_), .. })));
    if m == HandoffOpen201go {
        v.switch_pop = at;
    }
    if m == HandoffFailed201gf {
        *v.switch_next.borrow_mut() = Some((None, of_row(&scene_row("context_handoff", "pending"))));
    }
    v.list.reset(v.model.items.len());
    v.list.scroll_to_end();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(sent: Vec<usize>, left_out: Vec<usize>, cut: usize) -> Built {
        Built { text: "<handoff>\n</handoff>\n".into(), tokens: 2140, first: 1, last: 9, sent, left_out, cut }
    }

    #[test]
    fn what_was_handed_reads_as_turns_tokens_and_what_was_left_out() {
        assert_eq!(coverage(&built(vec![1, 6, 7, 8, 9], vec![2, 3, 4, 5], 1)), "Handed 5 turns, about 2.1k tokens. Turns 2 to 5 left out. 1 command output cut to its start and end.");
        assert_eq!(coverage(&built(vec![1], vec![], 0)), "Handed 1 turn, about 2.1k tokens.");
        assert_eq!(coverage(&built(vec![1, 3], vec![2], 3)), "Handed 2 turns, about 2.1k tokens. Turn 2 left out. 3 command outputs cut to their start and end.");
        assert_eq!(turn_list(&[2, 4, 6, 7, 9, 10, 11]), "2, 4, 6, 7 and 9 to 11");
    }

    #[test]
    fn rows_draw_one_divider_and_a_state_row_settles_the_divider_of_its_run() {
        let row = |run: &str| serde_json::json!({ "type": "context_handoff", "run": run, "from": [{ "agent": "claude", "model": "opus" }], "to": { "agent": "antigravity" }, "state": "pending" });
        let mut items = vec![Item::Switch(of_row(&row("a")).unwrap()), Item::Switch(of_row(&row("b")).unwrap())];
        let Item::Switch(first) = &items[0] else { unreachable!() };
        let (from, to) = first.names();
        assert_eq!((from.as_ref(), to.as_ref()), ("Opus 5.5", "Antigravity"), "a model reads by its registry name, a model nothing named as its agent");
        settle(&mut items, &serde_json::json!({ "type": "context_handoff_state", "run": "a", "state": "failed", "reason": "Antigravity could not start." }));
        settle(&mut items, &serde_json::json!({ "type": "context_handoff_state", "run": "b", "state": "delivered", "delivered": built(vec![1], vec![], 0) }));
        let state = |i: &Item| match i {
            Item::Switch(Switch { handed: Some(h), .. }) => (h.state, h.reason.clone(), h.delivered.as_ref().map(|b| b.sent.clone())),
            _ => unreachable!(),
        };
        assert_eq!(state(&items[0]), (State::Failed, Some("Antigravity could not start.".into()), None));
        assert_eq!(state(&items[1]), (State::Delivered, None, Some(vec![1])));
        let changed = of_row(&serde_json::json!({ "type": "model_change", "from": { "agent": "claude", "model": "opus", "effort": "medium" }, "to": { "agent": "claude", "model": "opus", "effort": "high" } })).unwrap();
        let (from, to) = changed.names();
        assert_eq!((from.as_ref(), to.as_ref(), changed.handed), ("Opus 5.5 Medium", "Opus 5.5 High", None), "an effort change names the efforts");
        let unknown = of_row(&serde_json::json!({ "type": "model_change", "from": { "agent": "claude", "model": "opus" }, "to": { "agent": "claude", "model": "claude-test-9" } })).unwrap();
        assert_eq!(unknown.names().1.as_ref(), "claude-test-9", "a model the registry does not know reads as its id");
        let default = of_row(&serde_json::json!({ "type": "context_handoff", "run": "c", "from": [{ "agent": "claude", "model": "default" }], "to": { "agent": "antigravity" }, "state": "pending" })).unwrap();
        assert_eq!(default.names().0.as_ref(), "Opus 5.5", "the agent's default entry reads as its model, as the picker's row does");
    }
}
