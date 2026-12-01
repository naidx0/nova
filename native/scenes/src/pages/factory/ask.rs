//! The board's prompt box answers questions about the board (owner, Nov 6): a question goes with a compact snapshot of
//! the tickets to the workspace's default Pilot as a one-shot ask, and the answer shows in a card above the box.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use gpui::{
    div, AnyElement, App, Global, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{card, shimmer_text, Button};
use nova_kit::markdown::Look;
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};

use super::data::Ticket;
use super::FactoryState;

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const ASK_PAD: f32 = 14.;
const ASK_SCROLL_MAX_H: f32 = 240.;

pub const ASK_CARD: &str = "factory-ask-card";
pub const ASK_CLOSE: &str = "factory-ask-close";
pub const PLACEHOLDER: &str = "Set a goal, or ask about the board";
const CAP: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct AskCard {
    pub question: String,
    /// `None` while the Pilot is answering.
    pub answer: Option<Result<String, String>>,
}

type Job = Pin<Box<dyn Future<Output = Result<String, String>> + Send>>;

/// Stands in for the Pilot's answer (tests and the screenshot stage): called with the question and the snapshot.
pub struct AskHook(pub Arc<dyn Fn(String, String) -> Job + Send + Sync>);

impl Global for AskHook {}

/// A question ends with "?" or starts with what, which, why, how, when, who, is, are, did or can.
pub fn is_question(text: &str) -> bool {
    let t = text.trim();
    if t.ends_with('?') {
        return true;
    }
    let first = t
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_ascii_lowercase();
    [
        "what", "which", "why", "how", "when", "who", "is", "are", "did", "can",
    ]
    .contains(&first.as_str())
}

/// One line per ticket, newest first (highest id), at most 60: id, title, column, owner, checks and last update.
pub fn snapshot(tickets: &[Ticket]) -> String {
    let mut all: Vec<&Ticket> = tickets.iter().collect();
    nova_data::sequence_core::sort::by_key(&mut all, |t| std::cmp::Reverse(t.id));
    all.iter()
        .take(CAP)
        .map(|t| {
            let column = t.column().map_or("Later", |c| c.title());
            format!(
                "#{} | {} | {} | {} | checks {}/{} passed | updated {}",
                t.id,
                t.title,
                column,
                t.worker.words(),
                t.passed(),
                t.checks.len(),
                t.added
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Asks the default Pilot about the board; the card opens at once and fills when the answer arrives.
pub fn ask(question: &str, window: &mut Window, cx: &mut App) {
    let q = question.trim().to_string();
    let snap = snapshot(&super::state(cx).tickets);
    let job: Job = if let Some(h) = cx.try_global::<AskHook>() {
        (h.0)(q.clone(), snap)
    } else if let Some(api) = nova_data::api(cx) {
        let q = q.clone();
        Box::pin(async move { api.board_ask(q, snap).await.map_err(|e| e.message) })
    } else {
        Box::pin(async { Err("No Pilot is connected here.".to_string()) })
    };
    let asked = q.clone();
    super::update(window, cx, |s| {
        s.ask = Some(AskCard {
            question: asked,
            answer: None,
        })
    });
    let (tx, rx) = nova_data::async_channel::bounded(1);
    nova_data::seq_shell::rt::spawn(async move {
        let _ = tx.send(job.await).await;
    });
    cx.spawn(async move |cx| {
        if let Ok(r) = rx.recv().await {
            let _ = cx.update(|cx| {
                if let Some(c) = cx
                    .default_global::<FactoryState>()
                    .ask
                    .as_mut()
                    .filter(|c| c.question == q && c.answer.is_none())
                {
                    c.answer = Some(r);
                }
                cx.refresh_windows();
            });
        }
    })
    .detach();
}

pub fn close(window: &mut Window, cx: &mut App) {
    super::update(window, cx, |s| s.ask = None);
}

/// The answer card: the question, the Pilot's answer in Markdown, and a Close pill.
pub fn answer_card(c: &AskCard, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let body = match &c.answer {
        None => shimmer_text(
            "Asking the Pilot",
            Role::BODY,
            t.text2,
            t.text1,
            true,
            window,
            cx,
        )
        .into_any_element(),
        Some(Err(e)) => label(e.clone(), Role::BODY, t.text2).into_any_element(),
        Some(Ok(a)) => nova_kit::markdown::view(
            "factory-ask-answer",
            &crate::chat::markdown::parse(a),
            Look {
                size: 14.0,
                line: 21.0,
                color: t.text1,
            },
            cx,
        )
        .into_any_element(),
    };
    let close = Button::secondary_pill(ASK_CLOSE, "Close").on_click(|_, w, cx| close(w, cx));
    card(cx)
        .debug_selector(|| ASK_CARD.into())
        .w_full()
        .p(u(ASK_PAD))
        .flex()
        .flex_col()
        .gap(u(8.))
        .child(
            label(c.question.clone(), Role::META, t.text2)
                .whitespace_nowrap()
                .text_ellipsis(),
        )
        .child(
            div()
                .id("factory-ask-scroll")
                .max_h(u(ASK_SCROLL_MAX_H))
                .overflow_y_scroll()
                .child(body),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .child(div().debug_selector(|| ASK_CLOSE.into()).child(close)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::super::data::{goal, Status};
    use super::{is_question, snapshot};

    #[test]
    fn questions_are_told_from_goals() {
        for q in [
            "what is blocked?",
            "Which tickets failed",
            "Why is #4 stuck",
            "how many are done",
            "When did it ship",
            "who owns signup",
            "Is the board green",
            "are any checks failing",
            "Did Ada finish",
            "Can you list Needs you",
            "ship dark mode?",
            "  What now  ",
        ] {
            assert!(is_question(q), "{q}");
        }
        for g in [
            "Fix the signup page",
            "Ship dark mode",
            "Whatever it takes, add logs",
            "Issue a refund flow",
            "Island map",
            "Cancel the export job",
            "",
            "   ",
        ] {
            assert!(!is_question(g), "{g}");
        }
    }

    #[test]
    fn the_snapshot_is_newest_first_capped_at_60_with_every_field() {
        let tickets: Vec<_> = (1..=75).map(|i| goal(i, &format!("Goal {i}"))).collect();
        let s = snapshot(&tickets);
        let lines: Vec<&str> = s.lines().collect();
        assert_eq!(lines.len(), 60);
        assert!(
            // BRAND 11: the first station is Plan.
            lines[0].starts_with("#75 | Goal 75 | Plan | "),
            "{}",
            lines[0]
        );
        assert!(lines[59].starts_with("#16 | Goal 16 | "), "{}", lines[59]);
        assert_eq!(
            lines[0],
            "#75 | Goal 75 | Plan | Model Unassigned | checks 0/3 passed | updated Now"
        );
        let mut parked = goal(1, "Later one");
        parked.status = Status::Later;
        assert!(snapshot(&[parked]).contains("| Later |"));
        assert_eq!(snapshot(&[]), "");
    }
}
