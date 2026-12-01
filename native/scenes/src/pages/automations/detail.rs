//! 308 automation detail (header card, runs table, prompt) and 309 a run's log.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, Div, ElementId, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{card, card_header, hover_mix, hover_state, mix, row_fade_listener, Button, ButtonKind, Toggle};
use nova_kit::icons::{icon, mark};
use crate::pages::home::ui::mate_mark;
use nova_kit::typeface::{figures, label, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_2, sp_4, sp_5, sp_6, sp_7, sp_8};
use nova_shell::{HeaderTitle, Route};

use super::data::{Automation, Runner, RunStatus, Trigger};
use super::store::Store;
use super::widgets::{column, ic, runner_label, timed, RUN_ROW_H, RUN_ROW_LAST_H};
use super::{go, go_to, Page};

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const DETAIL_HEAD_H: f32 = 71.;
const DETAIL_SECTION_HEAD_H: f32 = 46.;
const RUNS_HEAD_H: f32 = 33.;
const PROMPT_PAD_X: f32 = 14.;
const META_PAD_Y: f32 = 12.;
const META_LINE_H: f32 = 18.;
const ACTION_ROW_H: f32 = 32.;
const ACTION_ROW_PAD_X: f32 = 14.;
const RESULT_CARD_H: f32 = 53.;
// The send circle's inset inside the 44 Ask pill: (44 - 32) / 2.
const ASK_SEND_INSET: f32 = 6.;

fn missing(name: &str, cx: &mut App) -> Page {
    let back = Button::secondary("auto-gone-back", "All routines").on_click(|_, window, cx| go("", window, cx));
    let body = nova_kit::controls::empty_state("automation", "This routine is gone", Some(back), cx);
    Page { title: HeaderTitle::BreadcrumbBack("Routines".into(), name.to_string().into(), nova_shell::Route::Automations), right: None, body: body.into_any_element() }
}

fn edit(store: &Entity<Store>, id: &str, window: &mut Window, cx: &mut App) {
    if let Some(kind) = store.update(cx, |s, cx| s.edit(id, cx)) {
        go(&format!("new/{}", kind.slug()), window, cx);
    }
}

/// The meta line under the title (308): trigger summary with its icon, the runner, the channel.
fn meta(a: &Automation, narrow: bool, cx: &App) -> Div {
    let t = cx.theme();
    let trig_icon = match &a.trigger {
        Trigger::Schedule(_) => "clock",
        other => super::data::glyph(other.kind().icon()),
    };
    div()
        .flex()
        .items_center()
        .gap(u(16.))
        .child(div().flex().items_center().gap(u(6.)).child(icon(trig_icon, 12., t.text3)).child(timed(a.trigger.summary(), Role::SECONDARY, t.text3)))
        .when(!narrow, |d| d.child(runner_label(&a.runner, Role::SECONDARY, t.text3, cx).gap(u(6.))))
        .when(!narrow && !a.post_to.is_empty(), |d| d.child(label(nova_kit::typeface::channel_name(&a.post_to), Role::SECONDARY, t.text3)))
}

/// The header's Edit beside the filled Run now: the grey Quiet pill (BRAND 16 keeps the outline for a row's one small
/// action). Narrow, it keeps its pencil only, so the title never runs under the buttons.
pub(super) fn header_edit(narrow: bool) -> Button {
    if narrow {
        Button::icon_only("auto-detail-edit", "pencil")
    } else {
        Button::new("auto-detail-edit", ButtonKind::Quiet).label("Edit").icon("pencil")
    }
}

/// The run page's Open thread: at 720 its icon only, as the detail page's Edit, so the breadcrumb keeps its time.
pub(super) fn open_thread(narrow: bool) -> Button {
    if narrow {
        Button::icon_only("auto-open-thread", "message")
    } else {
        Button::secondary("auto-open-thread", "Open thread").icon("message")
    }
}

pub fn detail(store: &Entity<Store>, id: &str, window: &mut Window, cx: &mut App) -> Page {
    let Some(a) = store.read(cx).item(id).cloned() else { return missing(id, cx) };
    let t = cx.theme().clone();
    // Too narrow for the reference 720: the meta keeps its trigger, the runs table its When and Result.
    let narrow = super::widgets::narrow(720., window);
    let (s, aid) = (store.clone(), a.id.clone());
    let toggle = Toggle::new(ElementId::Name(format!("auto-detail-on-{}", a.id).into()), a.enabled).on_change(move |on, _, cx| {
        s.update(cx, |s, cx| s.set_enabled(&aid, on, cx));
    });
    let (s, aid) = (store.clone(), a.id.clone());
    let edit_btn = header_edit(narrow).on_click(move |_, window, cx| edit(&s, &aid, window, cx));
    let (s, aid) = (store.clone(), a.id.clone());
    let run_btn = Button::new("auto-run-now", ButtonKind::Primary).label("Run now").icon("play").on_click(move |_, _, cx| {
        s.update(cx, |s, cx| s.run_now(&aid, cx));
    });
    let head = card(cx)
        .h(u(DETAIL_HEAD_H))
        .relative()
        .child(div().absolute().left(u(17.)).top_0().h_full().flex().items_center().child(ic(a.icon, 20., t.text1)))
        .child(
            div()
                .absolute()
                .left(u(53.))
                .top(u(16.5))
                .child(nova_kit::controls::card::title_detail(label(a.name.clone(), Role::PILOT_TITLE, t.text1), Some(meta(&a, narrow, cx)))),
        )
        .child(div().absolute().right(u(16.)).top_0().h_full().flex().items_center().gap(u(8.)).child(div().mr(u(sp_2)).child(toggle)).child(edit_btn).child(div().debug_selector(|| "auto-run-now".into()).child(run_btn)));

    // Runs: title row, column labels 32, rows 44; When at 48.5, Result at 211, Time at 564.5,
    // Cost at 646.5 from the card's left edge.
    let at = |x: f32| div().absolute().left(u(x)).top_0().h_full().flex().items_center();
    let mut runs = card(cx)
        .child(
            div()
                .h(u(DETAIL_SECTION_HEAD_H))
                .px(u(sp_8))
                .flex()
                .items_center()
                .justify_between()
                .border_b(u(1.))
                .border_color(t.hairline)
                .child(label("Runs", Role::NAME, t.text1))
                .child(label(format!("{} total", a.runs_total), Role::SECONDARY, t.text2)),
        )
        .child(
            div()
                .relative()
                .h(u(RUNS_HEAD_H))
                .border_b(u(1.))
                .border_color(t.hairline)
                .child(at(48.5).child(label("When", Role::META, t.text3)))
                .child(at(211.).child(label("Result", Role::META, t.text3)))
                .when(!narrow, |d| d.child(at(564.5).debug_selector(|| "auto-runs-time".into()).child(label("Time", Role::META, t.text3))).child(at(646.5).child(label("Cost", Role::META, t.text3)))),
        );
    let n = a.runs.len();
    for (i, r) in a.runs.iter().enumerate() {
        let rid = ElementId::Name(format!("auto-run-{}-{i}", a.id).into());
        let hs = hover_state(rid.clone(), window, cx);
        let h = hover_mix(&hs, window, cx);
        let (status_icon, status_color) = match r.status {
            RunStatus::Passed => ("check", nova_kit::icons::tick_colour(true, &t)),
            RunStatus::Failed => ("x", nova_kit::icons::tick_colour(false, &t)),
            RunStatus::Running => ("clock", t.text3),
        };
        let aid = a.id.clone();
        let last = i + 1 == n;
        runs = runs.child(
            div()
                .id(rid)
                .debug_selector(move || format!("auto-run-{i}"))
                .relative()
                .h(u(if last { RUN_ROW_LAST_H } else { RUN_ROW_H }))
                .when(i + 1 < n, |d| d.border_b(u(1.)).border_color(t.hairline))
                .bg(mix(gpui::hsla(0., 0., 0., 0.), t.fill, h))
                .cursor_pointer()
                .on_hover(row_fade_listener(hs))
                .on_click(move |_, window, cx| go(&format!("run/{aid}/{i}"), window, cx))
                .child(at(14.5).child(icon(status_icon, 12., status_color)))
                .child(at(48.5).child(timed(r.when.clone(), Role::SECONDARY, t.text3)))
                .child(at(211.).child(label(r.result.clone(), Role::BODY, t.text1)))
                .when(!narrow, |d| d.child(at(564.5).child(figures(r.duration.clone(), Role::META, t.text3))).child(at(646.5).child(figures(r.cost.clone(), Role::META, t.text3)))),
        );
    }
    let (s, aid) = (store.clone(), a.id.clone());
    let prompt = card(cx)
        .child(card_header(
            "Prompt",
            Some(super::data::glyph("notepad")),
            Some(Button::secondary("auto-prompt-edit", "Edit").icon("pencil").on_click(move |_, window, cx| edit(&s, &aid, window, cx)).into_any_element()),
            cx,
        ))
        .child(div().px(u(PROMPT_PAD_X)).py(u(sp_6)).text_size(u(Role::MESSAGE.size)).line_height(u(nova_kit::typeface::line_of(Role::MESSAGE))).text_color(t.text1).child(a.prompt.clone()));
    let ask = ask_card(store, &a.id, cx);
    // A routine that never ran shows no Runs card: an empty table said "No runs yet".
    let runs = (n > 0).then(|| div().mt(u(sp_8)).child(runs).into_any_element());
    let children: Vec<AnyElement> =
        std::iter::once(head.into_any_element()).chain(runs).chain([div().mt(u(sp_8)).child(prompt).into_any_element(), div().mt(u(sp_8)).child(ask).into_any_element()]).collect();
    Page {
        title: HeaderTitle::BreadcrumbBack("Routines".into(), a.name.clone().into(), nova_shell::Route::Automations),
        right: None,
        body: column("auto-detail", 720., 19.5, children).into_any_element(),
    }
}

/// T40: "Ask about this automation", one direct pill field; the answer is a card under it (verdict, then the detail).
fn ask_card(store: &Entity<Store>, id: &str, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let field = store.read(cx).ask.clone();
    let (s, aid) = (store.clone(), id.to_string());
    field.update(cx, |f, _| f.on_submit(move |_, w, cx| {
        s.update(cx, |s, cx| s.ask_about(&aid, cx));
        w.refresh();
    }));
    let (s, aid) = (store.clone(), id.to_string());
    let empty = field.read(cx).text().trim().is_empty();
    let send = super::widgets::send_circle(
        "auto-ask-send",
        empty,
        move |w, cx| {
            s.update(cx, |s, cx| s.ask_about(&aid, cx));
            w.refresh();
        },
        cx,
    );
    let answer = store.read(cx).answer.clone().filter(|(a, _, _)| a == id);
    // The field's placeholder says "Ask about this routine"; a label over it said it again (review 10: no doubled UI).
    let mut col = div().debug_selector(|| "auto-ask-block".into()).flex().flex_col().gap(u(10.)).child(
        div()
            .debug_selector(|| "auto-ask".into())
            // The send sits in the pill, as in the chat box (Max, Nov 24: one send, the New thread's).
            .child(nova_kit::controls::pill_host(&field, None, false, cx).pr(u(ASK_SEND_INSET)).gap(u(sp_4)).child(send)),
    );
    if let Some((_, verdict, did)) = answer {
        col = col.child(
            card(cx)
                .debug_selector(|| "auto-answer".into())
                .px(u(sp_8))
                .py(u(META_PAD_Y))
                .flex()
                .flex_col()
                .gap(u(4.))
                .child(label(verdict, Role { weight: gpui::FontWeight::MEDIUM, ..Role::MESSAGE }, t.text1))
                .child(label(did, Role::SECONDARY, t.text2)),
        );
    }
    col
}

/// 309: the meta row, the step list (Check rows 32 tall, times mono right) and the result card.
pub fn run_log(store: &Entity<Store>, id: &str, n: usize, window: &mut Window, cx: &mut App) -> Page {
    let Some(a) = store.read(cx).item(id).cloned() else { return missing(id, cx) };
    let Some(r) = a.runs.get(n).cloned() else { return missing(&a.name, cx) };
    let t = cx.theme().clone();
    let item = |lead: AnyElement, text: String, cx: &App| {
        let t = cx.theme();
        div().flex().items_center().gap(u(6.)).child(lead).child(label(text, Role::BODY, t.text2))
    };
    let runner = runner_label(&a.runner, Role::BODY, t.text2, cx).gap(u(6.));
    let model = item(nova_kit::centered(14., 14.).children(nova_kit::catalog::model_mark(r.model.name(), 12., &t)).into_any_element(), r.model.name().into(), cx);
    let sandbox = item(icon("laptop", 14., t.text2).into_any_element(), a.sandbox.clone(), cx);
    let mut meta = div().h(u(META_LINE_H)).flex().items_center().gap(u(16.)).child(runner).child(model).child(sandbox);
    if !r.cost.is_empty() {
        meta = meta.child(label(r.cost.clone(), Role::BODY, t.text2));
    }
    if r.tokens > 0 {
        meta = meta.child(label(format!("{} tokens", thousands(r.tokens)), Role::BODY, t.text2));
    }
    let mut steps = card(cx).py(u(sp_4)).flex().flex_col();
    for s in &r.steps {
        let color = if s.warn { t.warn } else if s.icon == "check" { t.ok } else { t.text3 };
        steps = steps.child(
            div()
                .h(u(ACTION_ROW_H))
                .px(u(ACTION_ROW_PAD_X))
                .flex()
                .items_center()
                .child(div().w(u(24.)).child(ic(s.icon, 14., color)))
                .child(label(s.text.clone(), Role::BODY, t.text1))
                .child(div().flex_1())
                .child(figures(s.at.clone(), Role::META, t.text3)),
        );
    }
    let result_who = match &a.runner {
        Runner::Pilot(m) => mark(*m, 22., &t).into_any_element(),
        Runner::Mate(m) => mate_mark(m.spec, 22., &t),
        Runner::Model(m) => nova_kit::centered(22., 22.).children(nova_kit::catalog::model_mark(m.name(), 16., &t)).into_any_element(),
    };
    let mut children: Vec<AnyElement> = vec![meta.into_any_element(), div().mt(u(12.)).child(steps).into_any_element()];
    if !r.summary.is_empty() {
        children.push(
            div()
                .mt(u(sp_8))
                .child(
                    card(cx)
                        .min_h(u(RESULT_CARD_H))
                        .px(u(sp_8))
                        .py(u(sp_5))
                        .flex()
                        .items_center()
                        .gap(u(sp_7))
                        .debug_selector(|| "auto-run-result".into())
                        .child(div().flex_none().child(result_who))
                        // Wraps when the column is narrow; one line at the reference width.
                        .child(div().flex_1().min_w_0().text_size(u(Role::MESSAGE.size)).line_height(u(nova_kit::typeface::line_of(Role::MESSAGE))).text_color(t.text1).child(r.summary.clone())),
                )
                .into_any_element(),
        );
    }
    let post_to = a.post_to.clone();
    let thread = r.thread;
    let open = open_thread(super::widgets::narrow(720., window)).on_click(move |_, window, cx| {
        let to = match thread {
            Some(t) => format!("t{t}"),
            None => post_to.clone(),
        };
        go_to(Route::Channel(to.into()), window, cx);
    });
    let crumb = a.name.clone();
    Page {
        title: HeaderTitle::BreadcrumbBack(crumb.into(), format!("Run, {}", r.title).into(), super::route(&format!("detail/{id}"))),
        right: Some(div().debug_selector(|| "auto-open-thread".into()).child(open).into_any_element()),
        body: column("auto-run", 720., 19.5, children).into_any_element(),
    }
}

fn thousands(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn thousands_groups_digits() {
        assert_eq!(super::thousands(9840), "9,840");
        assert_eq!(super::thousands(1234567), "1,234,567");
        assert_eq!(super::thousands(12), "12");
    }
}
