//! The one-question-per-step flow (Max, Nov 22: "typeform-style"): Add provider asks its questions here, one at a
//! time, inside its pop-up; Add tool and Add plugin use the same flow. Each step is a question, an optional quiet line
//! under it, one body (a field, a list of choices), then Back on the left and the step's primary on the right.

use gpui::{div, AnyElement, App, Div, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window};
use nova_kit::controls::card;
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_2, sp_4};
use nova_kit::{u, ActiveTheme};
use std::rc::Rc;

/// What a step's button does.
pub type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// One step: where it stands (`at` of `of`, from 0), its question, the line under it and its body.
pub struct Step {
    pub at: usize,
    pub of: usize,
    pub question: SharedString,
    pub hint: Option<SharedString>,
    pub body: AnyElement,
}

/// The progress marks' size: one short bar per step, the ones done and the current one in the text colour.
const MARK_W: f32 = 16.;
pub(super) const MARK_H: f32 = 3.;

/// The step's progress: "2 of 3" and a bar per step (`<id>-step:<at+1>of<of>` names it for the tests).
fn progress(id: &str, at: usize, of: usize, cx: &App) -> Div {
    let t = cx.theme();
    let sel = format!("{id}-step:{}of{of}", at + 1);
    let mut bars = div().flex().items_center().gap(u(sp_2));
    for i in 0..of {
        bars = bars.child(div().w(u(MARK_W)).h(u(MARK_H)).rounded(u(MARK_H)).bg(if i <= at { t.text1 } else { t.hairline }));
    }
    div().debug_selector(move || sel).flex().items_center().gap(u(sp_2)).child(bars).child(label(format!("{} of {of}", at + 1), Role::META, t.text3))
}

/// The step drawn in a card body: progress, question, hint, body, then the footer (Back, when there is a step to go
/// back to, and the primary, unless the step has none to offer yet). Selectors: `<id>-question:<words>`, `<id>-back`,
/// `<id>-next:<word>`.
pub fn flow(id: &str, step: Step, back: Option<Act>, next: Option<(&str, Act)>, cx: &App) -> Div {
    let t = cx.theme().clone();
    let q = step.question.clone();
    let qsel = format!("{id}-question:{q}");
    let mut body = div()
        .px(u(card::PAD))
        .flex()
        .flex_col()
        .gap(u(sp_4))
        .child(progress(id, step.at, step.of, cx))
        .child(div().pt(u(sp_2)).debug_selector(move || qsel).child(label(q, Role::BODY, t.text1)));
    if let Some(h) = step.hint {
        body = body.child(label(h, Role::SECONDARY, t.text3));
    }
    body = body.child(div().pt(u(sp_2)).child(step.body));
    let go = next.map(|(word, act)| (format!("{id}-next:{word}"), card::primary(gpui::ElementId::Name(format!("{id}-next").into()), word.to_string()).on_click(move |_, w, cx| act(w, cx))));
    let back = back.map(|b| {
        let sel = format!("{id}-back");
        (sel.clone(), card::quiet(gpui::ElementId::Name(sel.into()), "Back").on_click(move |_, w, cx| b(w, cx)))
    });
    let foot = card::decision_footer(&format!("{id}-foot"), go.into_iter().chain(back));
    div().flex().flex_col().child(body).child(foot)
}
