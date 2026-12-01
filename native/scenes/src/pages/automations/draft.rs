//! 302 automation draft: the conversation that turns a sentence into an automation, with the draft
//! card (When, Who, Do, Where; Test run, Turn on) and the "Refine the draft" composer.
//!
//! The column is the chat column (720, centred) anchored to the composer: messages stack upwards
//! and scroll when they outgrow the window. Message: avatar or mark 32, name 14/500 at 47, time
//! mono 12 text-3 12 after it, body 15/400 line 23 centred 25 below the name; 69 between
//! consecutive single-line messages.

use gpui::{div, relative, AnyElement, App, Div, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{avatar, card, pill_tag, Button, ButtonKind};
use nova_kit::icons::mark;
use nova_kit::typeface::{figures, label, Role};
use nova_kit::units::{CHAT_COLUMN, sp_2, sp_12, sp_16};
use nova_kit::{u, ActiveTheme};
use nova_shell::HeaderTitle;

use super::data::{Message, Repeat, Schedule, Speaker, Trigger};
use super::store::Store;
use super::widgets::{form_row, ic, Dropdown, Lead};
use super::{go, Page};

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const DRAFT_NAME_LINE_H: f32 = 18.;
const DRAFT_ROW_H: f32 = 46.;
const DRAFT_ROW_PAD_X: f32 = 14.;
const DRAFT_LAST_ROW_H: f32 = 43.;
const DRAFT_REFINE_H: f32 = 46.;
const DRAFT_REFINE_FIELD_H: f32 = 46.;
const DRAFT_COMPOSER_CLEAR: f32 = 22.;
// The refine composer's inset and the gap between its parts: the send circle sits (46 - SEND_D) / 2 from the edge.
const REFINE_EDGE: f32 = (DRAFT_REFINE_H - nova_kit::controls::composer::SEND_D) / 2.;

// The card sits indented to the message's text.
const TEXT_X: f32 = 46.;
fn message(ix: usize, m: &Message, cx: &App) -> Div {
    let t = cx.theme();
    let (who, name): (AnyElement, String) = match &m.who {
        Speaker::Me => {
            let (name, initials) = crate::pages::home::platform::me();
            (avatar(initials, 32., crate::people::fill(crate::people::ME)).into_any_element(), name.to_string())
        }
        Speaker::Pilot(c) => (mark(*c, 32., t).into_any_element(), c.name().into()),
        Speaker::App => (nova_kit::centered(32., 32.).child(ic("spark", 20., t.text2)).into_any_element(), "Sequence".into()),
    };
    div()
        .flex()
        .items_start()
        .child(div().flex_none().w(u(47.)).child(who))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().h(u(DRAFT_NAME_LINE_H)).flex().items_center().gap(u(12.)).child(label(name, Role::NAME, t.text1)).child(figures(m.time.clone(), Role::META, t.text3)))
                .child(div().mt(u(sp_2)).text_size(u(Role::MESSAGE.size)).line_height(u(nova_kit::typeface::line_of(Role::MESSAGE))).text_color(t.text1).child(nova_kit::selectable::selectable(format!("auto-draft:msg-{ix}"), gpui::StyledText::new(m.text.clone())))),
        )
}

/// The When choices the draft card offers; the full form has the rest.
fn when_options() -> Vec<(String, Trigger)> {
    let mut hourly = Schedule::daily("09:00", false);
    hourly.repeat = Repeat::Hourly;
    [hourly, Schedule::daily("09:00", false), Schedule::daily("09:00", true), Schedule::weekly(0, "09:00"), Schedule::daily("18:00", false)]
        .into_iter()
        .map(|s| (s.summary(), Trigger::Schedule(s)))
        .collect()
}

fn draft_card(store: &Entity<Store>, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let card_data = store.update(cx, |s, _| s.draft().card.clone());
    let when_text = card_data.trigger.summary_in(&store.read(cx).home_tz);
    let opts = when_options();
    let s = store.clone();
    let picks = opts.clone();
    let when = Dropdown::new("auto-draft-when", when_text.clone())
        .lead(Lead::Icon("clock"))
        .options(opts.iter().map(|(n, _)| (Lead::None, n.clone().into())), opts.iter().position(|(n, _)| *n == when_text))
        .on_pick(move |i, _, cx| {
            let trig = picks[i].1.clone();
            s.update(cx, |s, cx| s.set_draft_card(|c| c.trigger = trig, cx))
        });
    let (runners, places) = {
        let s = store.read(cx);
        (s.runners.clone(), s.sandboxes.clone())
    };
    let s = store.clone();
    let rs = runners.clone();
    let who = Dropdown::new("auto-draft-who", card_data.runner.name())
        .lead(Lead::Runner(card_data.runner.clone()))
        .options(runners.iter().map(|r| (Lead::Runner(r.clone()), r.name())), runners.iter().position(|r| *r == card_data.runner))
        .on_pick(move |i, _, cx| {
            let r = rs[i].clone();
            s.update(cx, |s, cx| s.set_draft_card(|c| c.runner = r, cx))
        });
    let s = store.clone();
    let where_ = Dropdown::new("auto-draft-where", card_data.sandbox.clone())
        .lead(Lead::Icon("laptop"))
        .options(places.iter().map(|n| (Lead::None, n.clone())), places.iter().position(|n| n.as_ref() == card_data.sandbox))
        .on_pick(move |i, _, cx| {
            let place = places[i].to_string();
            s.update(cx, |s, cx| s.set_draft_card(|c| c.sandbox = place, cx))
        });
    let s = store.clone();
    let test = Button::secondary("auto-draft-test", "Test run").icon("play").on_click(move |_, window, cx| {
        if let Some(id) = s.update(cx, |s, cx| s.test_run_draft(cx)) {
            go(&format!("detail/{id}"), window, cx);
        }
    });
    let s = store.clone();
    let turn_on = Button::new("auto-draft-on", ButtonKind::Primary).label("Turn on").on_click(move |_, window, cx| {
        if let Some(id) = s.update(cx, |s, cx| s.turn_on_draft(cx)) {
            go(&format!("detail/{id}"), window, cx);
        }
    });
    card(cx)
        .child(
            div()
                .h(u(DRAFT_ROW_H))
                .px(u(DRAFT_ROW_PAD_X))
                .flex()
                .items_center()
                .border_b(u(1.))
                .border_color(t.hairline)
                .child(div().w(u(25.)).child(ic(card_data.icon, 16., t.text1)))
                .child(label(card_data.name.clone(), Role::NAME, t.text1))
                .child(div().flex_1())
                .child(pill_tag("Draft", None, cx)),
        )
        .child(form_row("When", None, when, false, cx))
        .child(form_row("Who", None, who, false, cx))
        .child(form_row("Do", None, div().max_w(u(520.)).overflow_hidden().child(nova_kit::typeface::styled(Role::BODY, t.text2).child(nova_kit::selectable::selectable("auto-draft:prompt", gpui::StyledText::new(card_data.prompt.clone())))), false, cx))
        .child(form_row("Where", None, where_, false, cx))
        .child(form_row("Post to", None, label(nova_kit::typeface::channel_name(&card_data.post_to), Role::SECONDARY, t.text2), false, cx))
        // Review 14: the card's decision row splits its width between the two, 8 apart.
        .child(
            div()
                .h(u(DRAFT_LAST_ROW_H))
                .px(u(DRAFT_ROW_PAD_X))
                .flex()
                .items_center()
                .gap(u(8.))
                .child(div().flex_1().debug_selector(|| "auto-draft-test".into()).child(test.fill()))
                .child(div().flex_1().debug_selector(|| "auto-draft-on".into()).child(turn_on.fill())),
        )
}

/// The refine composer (COMPONENTS C "Pill composer" 720 x 46) with an editable line.
fn composer(store: &Entity<Store>, cx: &App) -> Div {
    let t = cx.theme();
    let field = store.read(cx).refine.clone();
    let s = store.clone();
    let empty = field.read(cx).text().trim().is_empty();
    let send = super::widgets::send_circle(
        "auto-refine-send",
        empty,
        move |_, cx| {
            let text = s.read(cx).refine.read(cx).text().to_string();
            s.update(cx, |s, cx| s.refine_draft(&text, cx));
        },
        cx,
    );
    div()
        .flex_none()
        .w_full()
        .max_w(u(CHAT_COLUMN))
        .h(u(DRAFT_REFINE_H))
        .pl(u(REFINE_EDGE))
        .pr(u(REFINE_EDGE))
        .flex()
        .items_center()
        .debug_selector(|| "auto-refine".into())
        .rounded(u(nova_kit::units::radius::PILL))
        .bg(t.composer_box)
        .border(u(0.5))
        .border_color(t.border_composer)
        .shadow(t.shadow_composer())
        .gap(u(REFINE_EDGE))
        .child(div().flex_none().child(Button::new("auto-refine-add", ButtonKind::Icon).icon("plus")))
        .child(div().flex_1().min_w_0().h(u(DRAFT_REFINE_FIELD_H)).flex().items_center().child(field))
        .child(send)
}

pub fn page(store: &Entity<Store>, _window: &mut Window, cx: &mut App) -> Page {
    let messages = store.update(cx, |s, _| s.draft().messages.clone());
    let scroll = store.read(cx).draft_scroll.clone();
    let mut col = div().w_full().max_w(u(CHAT_COLUMN)).flex().flex_col().pb(u(sp_16)).debug_selector(|| "auto-draft-col".into());
    for (i, m) in messages.iter().enumerate() {
        col = col.child(div().mt(u(sp_12)).child(message(i, m, cx)));
        // The card follows the pilot's first answer, indented to the message text.
        if i == 1 {
            col = col.child(div().mt(u(12.)).ml(u(TEXT_X)).child(draft_card(store, cx)));
        }
    }
    let body = div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .id("auto-draft-scroll")
                .flex_1()
                .min_h(u(0.))
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .child(div().min_h(relative(1.)).px(u(super::widgets::GUTTER)).flex().flex_col().justify_end().items_center().child(col)),
        )
        .child(div().flex_none().pb(u(DRAFT_COMPOSER_CLEAR)).px(u(super::widgets::GUTTER)).flex().justify_center().child(composer(store, cx)));
    let s = store.clone();
    let close = Button::icon_only("auto-draft-close", "x").on_click(move |_, window, cx| {
        s.update(cx, |s, cx| {
            s.draft = None;
            cx.notify();
        });
        go("", window, cx);
    });
    // The card already says Draft (audit r4: two Draft tags on one screen); the header keeps only the close.
    let right = div().flex().items_center().child(div().debug_selector(|| "auto-draft-close".into()).child(close));
    Page {
        title: HeaderTitle::BreadcrumbBack("Routines".into(), "New routine".into(), nova_shell::Route::Automations),
        right: Some(right.into_any_element()),
        body: body.into_any_element(),
    }
}

