//! The demo thread (435): a first send that works with no agent program connected. `chat::thread`
//! builds it on fixture data whatever the app's source, so nothing is stored and no program runs;
//! the thread, its strip and the answer all say it is a demo, and Connect a provider stays one tap
//! away (Settings > Providers).
//!
//! A send plays one scripted Pilot turn (527): the run engine's own events, from the data below,
//! go through the live turn's builder, so the mark thinks, reads the pages in the folded work row,
//! waits on an approval card and answers, with the rows and in the order a real turn draws them.

use std::time::Duration;

use gpui::{Context, SharedString};
use nova_data::serde_json::{json, Value};
use nova_data::sequence_core::threadtools::APPROVAL_OPTIONS;
use nova_kit::icons::Mark;
use nova_kit::motion::MARK_LOOP;
use nova_kit::MarkState;

use super::data::{Item, Kind, Question, ThreadModel};
use super::real::Builder;
use super::view::{ThreadView, TurnGo};

/// The DM the demo lives on: `Route::Dm(KEY)` opens it (`chat::thread` keys views `dm:<key>`).
pub const KEY: &str = "demo";
/// Its view key, the `ThreadModel`'s too.
pub const VIEW_KEY: &str = "dm:demo";
/// The Pilot face it answers with.
pub const MARK: Mark = Mark::Reviewer;
/// What the strip above its composer says.
pub const NOTE: &str = "Demo thread. No agent runs.";
/// What its empty hero says under the mark.
pub const SUB: &str = "A demo thread. Replies are simulated.";
/// The pages the scripted turn reads.
pub const PAGES: [&str; 3] = ["staging.example.com/signup", "staging.example.com/about", "staging.example.com/blog"];
/// What its approval card asks.
pub const ASKS: &str = "Point About and Blog at the new domain?";
/// The approval card's tag: its pick goes to the scripted turn, never to the core.
pub const ASK: &str = "demo:ask";
/// The answer after Approve, and after Deny: each names itself and the way on.
pub const ANSWER: &str = "About and Blog still link to the old domain; Signup is already on the new one. Approved, so the edit comes next. This turn is a demo: connect a provider and I do it for real.";
pub const ANSWER_DENIED: &str = "Left as they are: About and Blog still link to the old domain. This turn is a demo: connect a provider and I do it for real.";
/// The send the scenes stage the turn under.
pub const PROMPT: &str = "Which pages still link to the old domain?";

/// Whether `m` is the demo thread (its key is the flag: `chat::thread` builds the model).
pub fn is(m: &ThreadModel) -> bool {
    m.key.as_ref() == VIEW_KEY
}

/// The demo thread: a DM to the demo Pilot on fixture data (`real: None` — a send takes the
/// local turn path, never the store, seqd or a vendor CLI).
pub fn model() -> ThreadModel {
    ThreadModel {
        key: VIEW_KEY.into(),
        kind: Kind::Dm,
        name: "Demo".into(),
        placeholder: "Message Demo".into(),
        model_icon: "",
        model: "".into(),
        items: vec![],
        goal: None,
        pilot: Some((MARK, MarkState::Idle, SharedString::default())),
        members: None,
        real: None,
    }
}

/// One beat of the scripted turn: how long the Pilot works before it (in mark loops, so each
/// state shows whole loops of its mark), then the event a real turn would stream.
pub struct Beat {
    pub after: Duration,
    pub event: Value,
}

fn read(i: usize, status: &str) -> Value {
    json!({ "type": "step", "id": format!("read-{i}"), "kind": "read", "status": status, "label": "Read", "target": PAGES[i] })
}

/// The turn up to its approval card: a think, each page read, the card.
pub fn opening() -> Vec<Beat> {
    let mut beats = Vec::new();
    for i in 0..PAGES.len() {
        let lead = if i == 0 { MARK_LOOP * 2 } else { MARK_LOOP / 3 };
        beats.push(Beat { after: lead, event: read(i, "running") });
        beats.push(Beat { after: MARK_LOOP, event: read(i, "done") });
    }
    beats.push(Beat { after: MARK_LOOP / 3, event: json!({ "type": "question", "title": ASKS, "options": APPROVAL_OPTIONS, "tag": ASK }) });
    beats
}

/// The turn after the person's pick: the answer, then the end.
pub fn closing(approved: bool) -> Vec<Beat> {
    vec![
        Beat { after: MARK_LOOP, event: json!({ "type": "text", "delta": if approved { ANSWER } else { ANSWER_DENIED } }) },
        Beat { after: Duration::ZERO, event: json!({ "type": "done" }) },
    ]
}

/// The pick lands on the card: its tag goes (it answers once) and the picked choice stays checked (`answers`).
fn resolve(q: &mut Question, option: usize) {
    q.other = "".into();
    q.picked = Some(option);
}

/// The scripted turn staged after `beats` opening beats and, with a pick, the whole closing (the scenes: the same
/// builder a live turn uses), the mark's state there, and the answered card's row and pick.
pub fn staged(beats: usize, pick: Option<bool>) -> (Vec<Item>, MarkState, Option<(usize, usize)>) {
    let mut items = vec![Item::bubble(PROMPT)];
    let mut b = Builder::new(true, MARK);
    b.live = true;
    let mut at = 0;
    let mut events: Vec<Beat> = opening().into_iter().take(beats).collect();
    if let Some(approved) = pick {
        events.extend(closing(approved));
    }
    for beat in &events {
        at += beat.after.as_millis() as i64;
        b.event(&mut items, &beat.event, at);
    }
    let card = items.iter_mut().enumerate().find_map(|(ix, i)| match i {
        Item::PilotLine { question: Some(q), .. } => Some((ix, q)),
        _ => None,
    });
    let state = match (card, pick) {
        (Some((ix, q)), Some(approved)) => {
            let option = if approved { 0 } else { 1 };
            resolve(q, option);
            return (items, MarkState::Done, Some((ix, option)));
        }
        (Some(_), None) => MarkState::Waiting,
        (None, _) if beats > 0 => MarkState::Reading,
        _ => MarkState::Thinking,
    };
    let label = match state {
        MarkState::Waiting => "Needs you".into(),
        _ => events.last().and_then(|b| Some(format!("Read {}", b.event["target"].as_str()?).into())).unwrap_or_else(|| "Thinking".into()),
    };
    items.push(Item::Thinking { mark: MARK, state, label, subs: vec![] });
    (items, state, None)
}

impl ThreadView {
    /// A send on the demo thread (527): the scripted turn plays through the live turn's own path, paced in mark
    /// loops (at once under reduced motion), stops like a real turn, and waits on its card for the person.
    pub(super) fn demo_turn(&mut self, cx: &mut Context<Self>) {
        if self.running() {
            return;
        }
        let still = cx.reduce_motion() || nova_kit::motion::resting();
        let (tx, rx) = nova_data::async_channel::bounded::<bool>(1);
        let task = cx.spawn(async move |this, cx| {
            for beat in opening() {
                if !still {
                    cx.background_executor().timer(beat.after).await;
                }
                if this.update(cx, |v, cx| v.demo_event(beat.event, cx)).is_err() {
                    return;
                }
            }
            this.update(cx, |v, cx| v.demo_mark(MarkState::Waiting, "Needs you", cx)).ok();
            let Ok(approved) = rx.recv().await else { return };
            for beat in closing(approved) {
                if !still {
                    cx.background_executor().timer(beat.after).await;
                }
                if this.update(cx, |v, cx| v.demo_event(beat.event, cx)).is_err() {
                    return;
                }
            }
            this.update(cx, |v, cx| v.end_turn(cx)).ok();
        });
        let mut b = Builder::new(true, MARK);
        b.live = true;
        self.live = Some(b);
        let thinking = Item::Thinking { mark: MARK, state: MarkState::Thinking, label: "Thinking".into(), subs: vec![] };
        if self.turn_move(TurnGo::Start { task, thinking }, cx).is_ok() {
            self.demo_pick = Some(tx);
        }
    }

    /// Approve or Deny on the demo's card: the card keeps the pick and the scripted turn goes on. Only the waiting
    /// turn's own card answers, once; nothing reaches the core.
    pub(super) fn demo_answer(&mut self, ix: usize, option: usize, cx: &mut Context<Self>) {
        let waiting = matches!(self.model.items.get(ix), Some(Item::PilotLine { question: Some(q), .. }) if q.other.as_ref() == ASK);
        if !waiting {
            return;
        }
        let Some(tx) = self.demo_pick.take() else { return };
        if tx.try_send(option == 0).is_err() {
            return;
        }
        if let Some(Item::PilotLine { question: Some(q), .. }) = self.model.items.get_mut(ix) {
            resolve(q, option);
        }
        self.refresh_questions(ix);
        self.demo_mark(MarkState::Thinking, "Thinking", cx);
    }

    /// The mark and its thinking row take `state` together.
    fn demo_mark(&mut self, state: MarkState, status: &str, cx: &mut Context<Self>) {
        if let Some(ix) = self.thinking_ix() {
            if let Some(Item::Thinking { state: s, label, .. }) = self.model.items.get_mut(ix) {
                *s = state;
                *label = status.to_string().into();
            }
            self.list.splice(ix..ix + 1, 1);
        }
        self.set_pilot_state(state, status, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::data::Item;
    use crate::chat::thread;
    use crate::pages::settings::clis;
    use gpui::TestAppContext;

    fn init(cx: &mut TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
    }

    fn installed() -> clis::Cli {
        clis::Cli {
            kind: "claude".into(),
            name: "Claude Code".into(),
            path: Some(std::path::PathBuf::from("/x/claude")),
            version: None,
            sign_in: clis::SignIn::SignedIn,
            account: None,
            env: Vec::new(),
            cwd: None,
            install: None,
        }
    }

    /// Onboarding's Skip lands on a new thread with nothing installed (312): the strip there offers
    /// the demo next to Connect; the demo thread's own strip labels it and keeps Connect, while a
    /// computer that has a program shows no warning strip at all.
    #[gpui::test]
    fn the_strip_offers_the_demo_then_labels_it(cx: &mut TestAppContext) {
        init(cx);
        cx.update(|cx| {
            clis::set(cx, vec![]);
        });
        let new_thread = cx.update(|cx| thread("new", cx));
        let demo = cx.update(|cx| thread(VIEW_KEY, cx));
        cx.update(|cx| {
            let (a, b) = (
                new_thread.read(cx).model.clone(),
                demo.read(cx).model.clone(),
            );
            assert!(
                crate::chat::connect_strip(&a, cx).is_some(),
                "nothing installed: the strip offers the demo and Connect"
            );
            assert!(
                crate::chat::connect_strip(&b, cx).is_some(),
                "the demo thread says what it is"
            );
        });
        cx.update(|cx| {
            clis::set(cx, vec![installed()]);
        });
        cx.update(|cx| {
            let (a, b) = (
                new_thread.read(cx).model.clone(),
                demo.read(cx).model.clone(),
            );
            assert!(
                crate::chat::connect_strip(&a, cx).is_none(),
                "a connected computer shows no warning"
            );
            assert!(
                crate::chat::connect_strip(&b, cx).is_some(),
                "the demo label stays"
            );
        });
    }

    fn send(v: &gpui::Entity<crate::chat::view::ThreadView>, text: &str, cx: &mut TestAppContext) {
        let composer = cx.update(|cx| v.read(cx).composer.clone());
        cx.update(|cx| {
            composer.update(cx, |c, cx| {
                c.set_text(text, cx);
                c.send(cx);
            })
        });
        cx.run_until_parked();
    }

    /// Lets the scripted turn play as far as it goes without the person.
    fn play(cx: &mut TestAppContext) {
        for _ in 0..40 {
            cx.executor().advance_clock(std::time::Duration::from_millis(500));
            cx.run_until_parked();
        }
    }

    /// The kind of each row, in order: the sequence a turn drew.
    fn kinds(items: &[Item]) -> Vec<&'static str> {
        items
            .iter()
            .map(|i| match i {
                Item::Bubble { .. } => "bubble",
                Item::Activity { .. } => "activity",
                Item::PilotLine { question: Some(_), .. } => "approval",
                Item::PilotLine { .. } => "answer",
                Item::Thinking { .. } => "thinking",
                _ => "other",
            })
            .collect()
    }

    fn card(items: &[Item]) -> (usize, crate::chat::data::Question) {
        items
            .iter()
            .enumerate()
            .find_map(|(ix, i)| match i {
                Item::PilotLine { question: Some(q), .. } => Some((ix, q.clone())),
                _ => None,
            })
            .expect("an approval card")
    }

    fn mark_state(v: &gpui::Entity<crate::chat::view::ThreadView>, cx: &mut TestAppContext) -> Option<MarkState> {
        cx.update(|cx| v.read(cx).model.pilot.as_ref().map(|c| c.1))
    }

    /// 527: a demo send plays one scripted Pilot turn with the rows a real turn draws, in a real
    /// turn's order: the mark thinks, reads the pages (one Read step each, in the folded work row),
    /// waits on an approval card, and answers once the person approves. A second send while it runs
    /// stays in the composer and never interleaves with it.
    #[gpui::test]
    fn a_demo_send_plays_one_scripted_turn_in_order(cx: &mut TestAppContext) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| clis::set(cx, vec![]));
        let v = cx.update(|cx| thread(VIEW_KEY, cx));
        assert!(cx.update(|cx| v.read(cx).model.real.is_none()), "a demo send can never reach the store or a provider");
        send(&v, "Which pages still link to the old domain?", cx);
        let mut seen = vec![mark_state(&v, cx)];
        for _ in 0..200 {
            cx.executor().advance_clock(std::time::Duration::from_millis(50));
            cx.run_until_parked();
            let s = mark_state(&v, cx);
            if seen.last() != Some(&s) {
                seen.push(s);
            }
        }
        assert_eq!(seen, [Some(MarkState::Thinking), Some(MarkState::Reading), Some(MarkState::Waiting)], "the mark's states, in order");
        let items = cx.update(|cx| v.read(cx).model.items.clone());
        assert_eq!(kinds(&items), ["bubble", "activity", "approval", "thinking"], "{items:?}");
        let Item::Activity { steps, .. } = &items[1] else { unreachable!() };
        let reads: Vec<_> = steps.iter().map(|s| s.text.to_string()).collect();
        assert!(reads.len() >= 2 && reads.iter().all(|r| r.starts_with("Read ")), "one Read step per page: {reads:?}");
        assert!(steps.iter().all(|s| !s.running), "the pages are read before the card");
        let (ix, q) = card(&items);
        let options: Vec<_> = q.options.iter().map(|o| o.0.to_string()).collect();
        assert_eq!(options, ["Approve", "Deny"]);

        // A second send while the turn waits: the draft stays, nothing new plays.
        send(&v, "and the footer?", cx);
        play(cx);
        cx.update(|cx| {
            let v = v.read(cx);
            assert_eq!(kinds(&v.model.items), ["bubble", "activity", "approval", "thinking"], "no interleaving");
            assert_eq!(v.composer.read(cx).text(cx), "and the footer?", "the draft is kept");
        });

        cx.update(|cx| {
            v.update(cx, |v, cx| {
                v.answer(ix, 0, cx);
                v.send_answer(ix, cx);
            })
        });
        assert_eq!(mark_state(&v, cx), Some(MarkState::Thinking), "Approve resumes the turn");
        play(cx);
        cx.update(|cx| {
            let v = v.read(cx);
            let items = &v.model.items;
            assert_eq!(kinds(items), ["bubble", "activity", "approval", "answer"], "{items:?}");
            let (_, q) = card(items);
            assert!(q.other.is_empty(), "the card is answered");
            assert_eq!(v.answers.get(&ix), Some(&0), "the card keeps Approve checked");
            let Item::PilotLine { mark, text, .. } = &items[3] else { unreachable!() };
            assert_eq!(*mark, MARK);
            assert!(text.to_lowercase().contains("demo") && text.contains("connect a provider"), "the answer names itself and the way on: {text}");
            assert_eq!(v.model.pilot.as_ref().map(|c| c.1), Some(MarkState::Done));
            assert!(!v.composer.read(cx).running());
        });
        // A second Send on the answered card plays nothing.
        cx.update(|cx| v.update(cx, |v, cx| v.send_answer(ix, cx)));
        play(cx);
        cx.update(|cx| assert_eq!(kinds(&v.read(cx).model.items).len(), 4));
    }

    /// Under reduced motion the turn lands as its final state: no beat waits on the clock.
    #[gpui::test]
    fn under_reduced_motion_the_turn_lands_at_once(cx: &mut TestAppContext) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| {
            clis::set(cx, vec![]);
            cx.set_reduce_motion(true);
        });
        let v = cx.update(|cx| thread(VIEW_KEY, cx));
        send(&v, "Which pages still link to the old domain?", cx);
        let ix = cx.update(|cx| {
            let items = &v.read(cx).model.items;
            assert_eq!(kinds(items), ["bubble", "activity", "approval", "thinking"], "{items:?}");
            card(items).0
        });
        cx.update(|cx| {
            v.update(cx, |v, cx| {
                v.answer(ix, 1, cx);
                v.send_answer(ix, cx);
            })
        });
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(kinds(&v.read(cx).model.items), ["bubble", "activity", "approval", "answer"]));
    }

    /// The 435 guarantee holds on the person's data: a whole demo turn, Approve included, writes no
    /// row to the store and never reaches the core.
    #[gpui::test]
    fn a_demo_turn_writes_nothing_to_the_store(cx: &mut TestAppContext) {
        init(cx);
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("demo-527"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let before = api.store.lock().unwrap().threads().unwrap().len();
        let v = cx.update(|cx| thread(VIEW_KEY, cx));
        assert!(cx.update(|cx| v.read(cx).model.real.is_none()));
        send(&v, "Which pages still link to the old domain?", cx);
        play(cx);
        let ix = cx.update(|cx| card(&v.read(cx).model.items).0);
        cx.update(|cx| {
            v.update(cx, |v, cx| {
                v.answer(ix, 0, cx);
                v.send_answer(ix, cx);
            })
        });
        play(cx);
        assert_eq!(cx.update(|cx| kinds(&v.read(cx).model.items)), ["bubble", "activity", "approval", "answer"]);
        assert_eq!(api.store.lock().unwrap().threads().unwrap().len(), before, "no thread stored");
    }
}
