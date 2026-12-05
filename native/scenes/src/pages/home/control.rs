//! 405/406 Control, since 1048 the cards under Mission Control's Needs you: Running, then the controls: permissions, the
//! monthly spend limit and parallel runs, then the Advanced disclosure. A custom limit shows the kit slider. No "Ask
//! before" guardrails: the person's own runs never ask (full auto), so there is nothing for them to choose.

use std::rc::Rc;

use gpui::{div, AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use nova_data::sequence_core::store::AuditRow;
use nova_kit::controls::{card, Button, Segmented, Slider};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme, Theme};
use nova_kit::units::{sp_1, sp_4, sp_5};

use super::backend;
use super::data::PilotStatus;
use super::ui::{at_right, at_x, clipped, home_head, lead, meta_ink, one_line, row, select_menu, Menu, CARD_GAP, PAD, ROW, TEXT_X};
use super::real::Setting;
use super::{change, update, Cap, HomeState, CAP_MAX, CAP_MIN, CAP_PRESET, SELECTS};

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const CONTROL_ADVANCED_H: f32 = 28.;
const CONTROL_CHEVRON_PAD_L: f32 = 6.;

/// A settings row as 405 draws it: 44 pitch, label 13.5 text-1 at inset 14, control at inset 14.
fn setting(text: &str, control: impl IntoElement, last: bool, t: &Theme) -> Div {
    row(44., last, t).child(at_x(PAD).child(label(text.to_string(), ROW, t.text1))).child(at_right(PAD).child(control))
}

fn menu(s: &HomeState, id: &'static str) -> Menu {
    let k = SELECTS.iter().position(|(i, _)| *i == id).unwrap_or(0);
    Menu {
        id,
        value: s.value(id).into(),
        options: SELECTS[k].1.iter().map(|o| (*o).into()).collect(),
        selected: s.picks[k],
        open: s.open_menu == Some(id),
        on_toggle: Rc::new(move |open, w, cx| update(w, cx, |s| s.open_menu = open.then_some(id))),
        on_pick: Rc::new(move |i, w, cx| change(Setting::Pick(id), w, cx, |s| s.pick(id, i))),
    }
}

fn control_card(s: &HomeState, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let preset = format!("${CAP_PRESET:.0} a month");
    let cap = Segmented::view("spend-cap", ["Off".to_string(), preset, "Custom".into()], s.cap as usize).on_change(|i, w, cx| {
        let c = [Cap::Off, Cap::Preset, Cap::Custom][i];
        change(Setting::Cap, w, cx, |s| s.set_cap(c))
    });
    let mut c = card(cx)
        .child(home_head("Controls", None, None, cx))
        .child(setting("Permissions", select_menu(menu(s, "permissions"), window, cx), false, &t))
        .child(setting("Spend limit", cap, false, &t));
    if s.cap == Cap::Custom {
        let span = CAP_MAX - CAP_MIN;
        let v = (s.custom_cap - CAP_MIN) / span;
        let slider = Slider::new("cap-slider", v, 19, 160.)
            .format(move |v| format!("${:.0}", CAP_MIN + v * span).into())
            .on_change(move |v, w, cx| {
                let usd = ((CAP_MIN + v * span) / 50.).round() * 50.;
                if (usd - cx.global::<HomeState>().custom_cap).abs() > 0.5 {
                    change(Setting::Cap, w, cx, |s| s.custom_cap = usd)
                }
            });
        let per = if s.cap_day { "a day" } else { "a month" };
        let ctl = div().flex().items_center().gap(u(sp_5)).child(slider).child(label(format!("${:.0} {per}", s.custom_cap), Role::META, meta_ink(&t)));
        c = c.child(setting("Custom limit", ctl, false, &t));
    }
    let paused = s.paused;
    let pause = Button::secondary("pause-all", if paused { "Resume" } else { "Pause" })
        .icon(if paused { "play" } else { "pause" })
        .on_click(move |_, w, cx| change(Setting::Paused, w, cx, |s| s.paused = !paused));
    c.child(setting("Parallel runs", select_menu(menu(s, "parallel"), window, cx), false, &t)).child(setting("Pause all Pilots", div().debug_selector(|| "pause-all".into()).child(pause), true, &t))
}

/// Running: every live run with its Pilot, its step and Stop. The store has no stop yet, so on real data Stop draws
/// inert (fail closed); on the sample it ends the run here. Drawn only while something runs ([`parts`]).
fn running_card(s: &HomeState, width: f32, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let live: Vec<(usize, PilotStatus)> = s.pilots.iter().cloned().enumerate().filter(|(_, c)| c.task.is_some()).collect();
    let count = div().debug_selector(|| "home-running-count".into()).child(nova_kit::controls::pill_tag(live.len().to_string(), None, cx)).into_any_element();
    let mut c = card(cx).child(home_head("Running", None, Some(count), cx));
    // Where a step does not fit beside its Pilot's name (the 720 window), every row puts it on a second line under the
    // name, as a Pilot's row in the sidebar reads, and never cuts it to a word.
    let room = |cap: &PilotStatus| width - 166. - 14. - 70. - if cap.meta.is_some() { 60. } else { 0. };
    let under = |cap: &PilotStatus| width - (PAD + 32.) - 14. - 70. - if cap.meta.is_some() { 60. } else { 0. };
    let stacked = live.iter().any(|(_, cap)| nova_kit::typeface::text_width(cap.task.as_deref().unwrap_or_default(), ROW, window) > room(cap));
    let more = window.use_keyed_state("control-running-more", cx, |_, _| false);
    let open = *more.read(cx);
    let hidden = live.len().saturating_sub(CONTROL_CAP);
    let tail = hidden > 0;
    let n = if tail && !open { CONTROL_CAP } else { live.len() };
    for (k, (i, cap)) in live.into_iter().take(n).enumerate() {
        let sel = format!("run-stop-{i}");
        let mut stop = Button::secondary(ElementId::Name(sel.clone().into()), "Stop");
        if !s.real {
            stop = stop.on_click(move |_, w, cx| {
                update(w, cx, |s| {
                    s.pilots[i].task = None;
                    s.overview.running = s.overview.running.saturating_sub(1);
                })
            });
        }
        let task = cap.task.clone().unwrap_or_default();
        let name = label(cap.who.name(), ROW, t.text1);
        let line = if stacked {
            row(56., k + 1 == n && !tail, &t).child(at_x(PAD + 32.).child(card::title_detail(name, Some(clipped(label(task, Role::META, meta_ink(&t)), under(&cap))))))
        } else {
            row(44., k + 1 == n && !tail, &t).child(at_x(PAD + 32.).child(name)).child(at_x(PAD + 152.).child(clipped(label(task, ROW, t.text1), room(&cap))))
        };
        c = c.child(
            line.debug_selector(move || format!("run-row-{i}"))
                .child(at_x(PAD).child(cap.who.glyph(22., &t)))
                .children(cap.meta.map(|m| at_right(PAD + 70.).child(label(m, Role::META, meta_ink(&t)))))
                .child(at_right(PAD).child(div().debug_selector(move || sel).child(stop))),
        );
    }
    if tail {
        c = c.child(super::ui::view_more_row("control-running-more", hidden, open, &t, move |w, cx| {
            more.update(cx, |o, _| *o = !*o);
            w.refresh();
        }));
    }
    c
}

fn disclosure(open: bool, t: &Theme) -> impl IntoElement {
    // 405/406 draw chevron-down collapsed and chevron-right open (SCREENS disagreement); this
    // follows the platform convention instead: right when collapsed, down when open.
    div()
        .id("control-advanced")
        .debug_selector(|| "control-advanced".into())
        .mt(u(sp_4))
        .h(u(CONTROL_ADVANCED_H))
        .w(u(140.))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_click(move |_, w, cx| update(w, cx, |s| s.advanced = !open))
        .child(div().w(u(PAD)).pl(u(CONTROL_CHEVRON_PAD_L)).child(icon(if open { "chevron-down" } else { "chevron-right" }, 12., t.text3)))
        .child(label("Advanced", ROW, if open { t.text1 } else { t.text2 }))
}

fn advanced_card(s: &HomeState, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    // The store's read-only audit trail (`Api::audit_log`), listed in the kit's card over the page; the sample keeps
    // the spec'd inert button.
    let audit = match backend::back(cx).filter(|_| s.real) {
        Some(b) => Button::secondary("audit-open", "Open").icon("external").on_click(move |_, w, cx| open_audit(&b, w, cx)),
        None => Button::secondary("audit-open", "Open").icon("external"),
    };
    card(cx)
        .mt(u(sp_1))
        .child(home_head("Advanced", None, None, cx))
        .child(setting("Per Pilot limits", Button::secondary("per-pilot", "Set").on_click(|_, w, cx| super::ui::go(nova_shell::Route::SettingsPage("pilots".into()), w, cx)), false, &t))
        .child(setting("Mode", select_menu(menu(s, "mode"), window, cx), false, &t))
        .child(setting("Run timeout", select_menu(menu(s, "timeout"), window, cx), false, &t))
        .child(setting("Internet for Pilots", select_menu(menu(s, "internet"), window, cx), false, &t))
        .child(setting("Retry failed runs", select_menu(menu(s, "retry"), window, cx), false, &t))
        .child(setting("Audit log", div().debug_selector(|| "audit-open".into()).child(audit), true, &t))
}

/// How many of the store's newest approvals the viewer lists, and its width.
const AUDIT_LIMIT: usize = 50;
const AUDIT_W: f32 = 640.0;

/// Reads the store's audit trail and lists it in the kit's card over the page (Manage in Sandboxes opens the same
/// way). A store error fails closed: the toast, no viewer.
fn open_audit(b: &backend::Back, window: &mut Window, cx: &mut App) {
    let rows = match b.api.audit_log(Some(AUDIT_LIMIT)) {
        Ok(r) => r,
        Err(e) => return backend::fail(e, cx),
    };
    let now = nova_data::now_ms();
    crate::pages::modal::open("Audit log", AUDIT_W, true, move |w, cx| audit_card(&rows, now, w, cx), window, cx);
}

/// The audit card: one row per approval, the decision's glyph, what was asked, and who asked it where and when.
fn audit_card(rows: &[AuditRow], now: i64, _window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    // An empty log is the card's head alone (minimal text, no "No approvals yet"); the rows sit in the shell's body.
    let mut c = div().flex().flex_col();
    let room = AUDIT_W - 2. * nova_kit::controls::dialog::PAD - TEXT_X;
    let n = rows.len();
    for (i, r) in rows.iter().enumerate() {
        let (g, ink) = match r.decision.as_deref() {
            Some("deny") => ("x", t.bad),
            None => ("clock", t.text3),
            Some(_) => ("check", t.ok),
        };
        let agent = crate::real::agent_mark(&r.agent).name();
        let when = backend::stamp(r.at, now);
        let detail = match one_line(&r.thread) {
            place if place.is_empty() => format!("{agent}, {when}"),
            place => format!("{agent} in {place}, {when}"),
        };
        c = c.child(
            row(56., i + 1 == n, &t)
                .debug_selector(move || format!("audit-row-{i}"))
                .child(lead(icon(g, 12., ink).into_any_element()))
                .child(at_x(TEXT_X).child(card::title_detail(clipped(label(r.label.clone(), ROW, t.text1), room), Some(clipped(label(detail, Role::META, meta_ink(&t)), room))))),
        );
    }
    c.into_any_element()
}

/// Above this window width the page splits into two columns (the Grok Bot control surface uses the whole width).
const CONTROL_CAP: usize = 6;

/// 1048: the Control cards under Mission Control's Needs you, in its one column: Running while something runs, then
/// the Controls with the Advanced disclosure. An empty section is not drawn (minimal text, no "Nothing running").
pub fn parts(s: &HomeState, width: f32, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let t = cx.theme().clone();
    let mut out = Vec::new();
    if s.pilots.iter().any(|c| c.task.is_some()) {
        out.push(div().debug_selector(|| "control-running".into()).child(running_card(s, width, window, cx)).into_any_element());
    }
    let mut controls = div().debug_selector(|| "control-controls".into()).flex_none().w(u(width)).flex().flex_col().gap(u(CARD_GAP));
    controls = controls.child(control_card(s, window, cx)).child(disclosure(s.advanced, &t));
    if s.advanced {
        controls = controls.child(advanced_card(s, window, cx));
    }
    out.push(controls.into_any_element());
    out
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, TestAppContext};
    use nova_shell::Chrome;

    /// T29 (Control was a blank page; Waiting on you and Control come together): Control is one page
    /// with Needs you (its rows carry their pills), Running (each live run with Stop) and the Controls, two
    /// columns above 1200 px wide.
    #[gpui::test]
    fn control_is_one_page_with_waiting_running_and_controls(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = super::super::scene(super::super::Preset::Control);
        let (_v, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, Chrome::Mac));
        cx.run_until_parked();
        let last = cx.update(|_, cx| cx.global::<super::HomeState>().waiting.last().map(|w| w.id.to_string())).expect("a row");
        let waiting = cx.debug_bounds(Box::leak(format!("wait-row-{last}").into_boxed_str())).expect("Needs you");
        let running = cx.debug_bounds("control-running").expect("Running");
        let controls = cx.debug_bounds("control-controls").expect("Controls");
        // Contract change (full auto 2e): the Guardrails row is gone (the person's own runs never ask), so the kit rows
        // checked here are Pause all alone, inside the Controls.
        assert!(cx.debug_bounds("pause-all").is_some_and(|b| controls.contains(&b.center())), "the kit rows");
        let s = cx.update(|_, cx| cx.global::<super::HomeState>().clone());
        assert!(!s.waiting.is_empty());
        for w in &s.waiting {
            for a in w.actions.iter().filter(|a| !matches!(a.id.as_ref(), "decline" | "dismiss" | "deny")) {
                let sel: &'static str = Box::leak(format!("wait-{}-{}", w.id, a.id).into_boxed_str());
                assert!(cx.debug_bounds(sel).is_some_and(|b| b.bottom() <= waiting.bottom()), "{sel} pill in the waiting rows");
            }
        }
        let live: Vec<usize> = s.pilots.iter().enumerate().filter(|(_, c)| c.task.is_some()).map(|(i, _)| i).collect();
        assert!(!live.is_empty());
        for i in &live {
            let sel: &'static str = Box::leak(format!("run-stop-{i}").into_boxed_str());
            assert!(cx.debug_bounds(sel).is_some_and(|b| running.contains(&b.center())), "{sel}");
        }
        assert!(running.top() > waiting.bottom(), "Running sits under Needs you");
        assert!(controls.top() > running.bottom(), "1048: one column, the controls under Running");
        let stop: &'static str = Box::leak(format!("run-stop-{}", live[0]).into_boxed_str());
        let at = cx.debug_bounds(stop).unwrap().center();
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
        assert!(cx.update(|_, cx| cx.global::<super::HomeState>().pilots[live[0]].task.is_none()), "Stop ends the run");
    }

    #[gpui::test]
    fn running_shows_six_rows_then_show_more_opens_the_rest(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = super::super::scene(super::super::Preset::Control);
        let (_v, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, Chrome::Mac));
        // Tall enough that Running, now under Needs you, is on screen.
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1600.)));
        cx.run_until_parked();
        cx.update(|w, cx| {
            super::update(w, cx, |s| {
                let base = s.waiting[0].clone();
                s.waiting.truncate(1);
                for k in 1..10 {
                    let mut it = base.clone();
                    it.id = format!("more-{k}").into();
                    s.waiting.push(it);
                }
                s.asked.clear();
                let live = s.pilots.iter().position(|c| c.task.is_some()).expect("a live run");
                let run = s.pilots[live].clone();
                s.pilots.retain(|c| c.task.is_none());
                for _ in 0..10 {
                    s.pilots.push(run.clone());
                }
            })
        });
        cx.run_until_parked();
        let running = |cx: &mut gpui::VisualTestContext| (0..40).filter(|i| cx.debug_bounds(Box::leak(format!("run-row-{i}").into_boxed_str())).is_some()).count();
        // 1048: Needs you is the full list (its own five-row test); Running keeps its six.
        assert_eq!(running(cx), 6, "six runs");
        let at = cx.debug_bounds("control-running-more").expect("the Show 4 more row").center();
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(running(cx), 10, "the click shows all ten");
    }

    /// Full auto 2e: the person's own runs never ask, so Home offers no "Ask before" choice and no Autonomy switch. Under
    /// every permission the Controls card draws no Guardrails row, chips or toggles, and Mission Control no switch;
    /// control: the Controls card is drawn.
    #[gpui::test]
    fn home_draws_no_autonomy_switch_and_no_guardrails(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = super::super::scene(super::super::Preset::Control);
        let (_v, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, Chrome::Mac));
        let n = crate::pages::settings::data::PILOT_ACCESS_NAMES.len();
        for k in 0..n {
            cx.update(|w, cx| super::update(w, cx, |s| s.pick("permissions", k)));
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
            assert!(cx.debug_bounds("control-controls").is_some() && cx.debug_bounds("pause-all").is_some(), "control: the Controls card is drawn ({k})");
            for gone in ["guardrails-edit", "guardrail-chips", "guardrail-rows", "home-autonomy", "home-pilots-decide"] {
                assert!(cx.debug_bounds(gone).is_none(), "{gone} is not drawn ({k})");
            }
        }
    }
}
