//! 303 to 307 new automation (one form, a card per trigger kind) and 311 its icon picker.
//!
//! Body column 720 from 19.5: the name card (icon button 44 and the name input 40, 14 inset), the
//! "Trigger" label and chips, the trigger's card, then the Run card, cards 16 apart.

use gpui::prelude::FluentBuilder;
use gpui::{
    deferred, div, AnyElement, App, Div, ElementId, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window,
};
use nova_kit::controls::{card, card_header, fade_listener, hover_mix, hover_state, mix, popover, Button, ButtonKind, Segmented, Toggle};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_5, sp_6, sp_7, sp_8};
use nova_kit::{u, ActiveTheme};
use nova_shell::HeaderTitle;

use super::data::{
    clock, search_icons, times, Field, Repeat, Runner, TriggerKind, DAYS, FROM_OPTIONS, GIT_EVENTS, REPLY_AS, RUN_FROM,
    TIME_ZONES,
};
use super::store::Store;
use super::widgets::{boxed_field, column, form_row, ic, value_field, Dropdown, Lead};
use super::{go, Page};

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const FORM_DAY_TOGGLE_H: f32 = 28.;
const ICON_CELL_H: f32 = 38.;
const ICON_EMPTY_H: f32 = 38.;
const ICON_SEARCH_H: f32 = 36.;
const ICON_SEARCH_PAD_X: f32 = 14.;
const ICON_PICKER_PAD: f32 = 10.;
const FORM_INPUT_H: f32 = 36.;
const ICON_WELL: f32 = 44.;
const FORM_NAME_PAD_Y: f32 = 14.;
const FORM_TRIGGER_LABEL_H: f32 = 12.;

type OnPick = Box<dyn Fn(&mut Window, &mut App)>;

/// ui-r4 #7: the form's one "selected" look, the kit's tint (Segmented's tint pills): a soft `selected` fill when picked,
/// bare text-3 when not, 28 tall and round; no outline, so it never reads as a second style beside the segment.
fn pick_pill(id: String, text: &str, on: bool, f: Option<OnPick>, window: &mut Window, cx: &mut App) -> gpui::Stateful<Div> {
    let t = cx.theme().clone();
    let eid = ElementId::Name(id.clone().into());
    let hs = hover_state(eid.clone(), window, cx);
    let h = if f.is_some() { hover_mix(&hs, window, cx) } else { 0. };
    div()
        .id(eid)
        .debug_selector(move || id)
        .flex_none()
        .h(u(FORM_DAY_TOGGLE_H))
        .px(u(sp_6))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(if on { mix(t.selected, t.border_control, h * 0.5) } else { mix(t.card, t.hover, h) })
        .child(label(text.to_string(), Role::SECONDARY, if on { t.text1 } else { t.text3 }))
        .when_some(f, |d, f| d.cursor_pointer().on_hover(fade_listener(hs)).on_click(move |_, w, cx| f(w, cx)))
}

/// A choice 28 tall (305 event, 307 run-from).
fn small_chip(id: String, text: &str, on: bool, f: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> impl IntoElement {
    pick_pill(id, text, on, Some(Box::new(f)), window, cx)
}

/// A choice this app cannot act on yet: drawn inert (no hover, no pointer) and faded like a disabled control.
fn inert_chip(id: String, text: &str, on: bool, window: &mut Window, cx: &mut App) -> impl IntoElement {
    pick_pill(id, text, on, None, window, cx).opacity(0.4)
}

/// A kit button wrapped so tests can find it by name.
fn named(sel: &'static str, b: impl IntoElement) -> Div {
    div().debug_selector(move || sel.to_string()).child(b)
}

/// A day pill (toggle on, then pick days): 32 wide, the form's one picked look.
fn day_chip(store: &Entity<Store>, i: usize, on: bool, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let s = store.clone();
    let f = move |_: &mut Window, cx: &mut App| s.update(cx, |s, cx| s.update_form(|f| f.schedule.days[i] = !f.schedule.days[i], cx));
    pick_pill(format!("auto-day-{i}"), DAYS[i], on, Some(Box::new(f)), window, cx).w(u(32.)).px_0()
}

fn names<T: AsRef<str>>(items: &[T]) -> Vec<(Lead, gpui::SharedString)> {
    items.iter().map(|s| (Lead::None, s.as_ref().to_string().into())).collect()
}

fn pick_index<T: AsRef<str>>(items: &[T], current: &str) -> Option<usize> {
    items.iter().position(|s| s.as_ref() == current)
}

fn sandbox_icon(name: &str) -> &'static str {
    use crate::pages::home::ui::device_glyph;
    match name {
        "Cloud" => device_glyph("cloud"),
        "Mac mini" => device_glyph("mac-mini"),
        _ => device_glyph("laptop"),
    }
}

fn schedule_card(store: &Entity<Store>, kind: TriggerKind, window: &mut Window, cx: &mut App) -> Div {
    let f = &store.read(cx).form;
    let sched = f.schedule.clone();
    let days_err = store.read(cx).error(kind, Field::Days, cx);
    let s = store.clone();
    let repeat = Segmented::view("auto-repeat", Repeat::ALL.map(|r| r.label()), Repeat::ALL.iter().position(|r| *r == sched.repeat).unwrap_or(1))
        .glide(72.)
        .on_change(move |i, _, cx| s.update(cx, |s, cx| s.update_form(|f| f.schedule.repeat = Repeat::ALL[i], cx)));
    let all_times = times();
    let s = store.clone();
    let tlist = all_times.clone();
    // The time reads as the reference sets it: the digits in mono, "AM" and "PM" in Inter (a whole mono line spaced
    // "9:00 AM" like a code sample, which spaced the editor's font badly).
    let at = Dropdown::new("auto-at", clock(&sched.time))
        .options(all_times.iter().map(|x| (Lead::None, clock(x).into())), pick_index(&all_times, &sched.time))
        .on_pick(move |i, _, cx| {
            let v = tlist[i].clone();
            s.update(cx, |s, cx| s.update_form(|f| f.schedule.time = v, cx))
        });
    // Every day unless "Specific days" is on; turning it on starts from the weekdays.
    let some = !sched.days.iter().all(|d| *d);
    let mut days = div().flex().items_center().gap(u(6.));
    for (i, &on) in sched.days.iter().enumerate() {
        days = days.child(day_chip(store, i, on, window, cx));
    }
    let s = store.clone();
    let pick = div().debug_selector(|| "auto-some-days".to_string()).child(Toggle::new("auto-some-days", some).on_change(move |on, _, cx| {
        s.update(cx, |s, cx| s.update_form(|f| f.schedule.days = if on { [true, true, true, true, true, false, false] } else { [true; 7] }, cx))
    }));
    let s = store.clone();
    let tz_names: Vec<&str> = TIME_ZONES.iter().map(|(n, _)| *n).collect();
    let tz = Dropdown::new("auto-tz", sched.tz.clone())
        .options(names(&tz_names), pick_index(&tz_names, &sched.tz))
        .on_pick(move |i, _, cx| s.update(cx, |s, cx| s.update_form(|f| f.schedule.tz = TIME_ZONES[i].0.to_string(), cx)));
    let hourly = sched.repeat == Repeat::Hourly;
    card(cx)
        .child(card_header("Schedule", Some("clock"), None, cx))
        .child(form_row("Repeat", None, repeat, false, cx))
        .when(!hourly, |d| d.child(form_row("At", None, at, false, cx)))
        .child(form_row("Specific days", if some { None } else { days_err }, pick, false, cx))
        .when(some, |d| d.child(form_row("On", days_err, days, false, cx)))
        .child(form_row("Time zone", None, tz, true, cx))
}

fn webhook_card(store: &Entity<Store>, kind: TriggerKind, _window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let (url, secret, filter, last, copied) = {
        let s = store.read(cx);
        (s.form.webhook.url.clone(), s.masked_secret(), s.form.filter.clone(), s.form.webhook.last_event.clone(), s.copied)
    };
    let err = store.read(cx).error(kind, Field::Filter, cx);
    let s = store.clone();
    let copy = div().debug_selector(|| "auto-copy-url".into()).child(
        Button::icon_only("auto-copy-url", if copied { "check" } else { "copy" }).icon_size(14.).on_click(move |_, _, cx| s.update(cx, |s, cx| s.copy_url(cx))),
    );
    let url_el = div().flex().items_center().gap(u(10.)).child(label(url, Role::MONO, t.text2)).child(copy);
    let s = store.clone();
    let secret_el = div()
        .flex()
        .items_center()
        .gap(u(14.))
        .child(label(secret, Role::MONO, t.text2))
        .child(named("auto-rotate", Button::secondary("auto-rotate", "Rotate").on_click(move |_, _, cx| s.update(cx, |s, cx| s.rotate_secret(cx)))));
    // A hook that never fired has no Last event row: it said "No events yet".
    let last_el = last.map(|l| div().flex().items_center().gap(u(6.)).child(icon("check", 12., t.text3)).child(label(l, Role::SECONDARY, t.text3)));
    let has_last = last_el.is_some();
    card(cx)
        .child(card_header("Webhook", Some(super::data::glyph("webhook")), None, cx))
        .child(form_row("URL", None, url_el, false, cx))
        .child(form_row("Secret", None, secret_el, false, cx))
        .child(form_row("Only when", err, value_field(&filter, 330., cx), !has_last, cx))
        .children(last_el.map(|l| form_row("Last event", None, l, true, cx)))
}

fn git_card(store: &Entity<Store>, kind: TriggerKind, window: &mut Window, cx: &mut App) -> Div {
    let (git, branches, repos) = {
        let s = store.read(cx);
        (s.form.git.clone(), s.form.branches.clone(), s.repos.clone())
    };
    let ev_err = store.read(cx).error(kind, Field::Events, cx);
    let br_err = store.read(cx).error(kind, Field::Branches, cx);
    let s = store.clone();
    // A folder on this computer shows by its name; the sample's repositories by theirs.
    let shown = |r: &str| match std::path::Path::new(r).is_absolute() {
        true => r.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or(r).to_string(),
        false => r.to_string(),
    };
    let picked = repos.clone();
    let repo = Dropdown::new("auto-repo", shown(&git.repo))
        .lead(Lead::Icon("git-pull-request"))
        .options(repos.iter().map(|r| (Lead::Icon("git-pull-request"), shown(r).into())), pick_index(&repos, &git.repo))
        .on_pick(move |i, _, cx| {
            let r = picked[i].clone();
            s.update(cx, |s, cx| s.update_form(|f| f.git.repo = r, cx))
        });
    // No repository to watch: say so on the row and offer to add one, instead of a menu with nothing in it.
    let s = store.clone();
    let repo: AnyElement = match repos.is_empty() {
        true => div()
            .debug_selector(|| "auto-repo-none".into())
            .flex()
            .items_center()
            .gap(u(12.))
            .child(label("No repos found in this workspace", Role::SECONDARY, cx.theme().text3))
            .child(named("auto-repo-add", Button::secondary("auto-repo-add", "Add repo").icon("plus").on_click(move |_, _, cx| s.update(cx, |s, cx| s.add_repo(cx)))))
            .into_any_element(),
        false => repo.into_any_element(),
    };
    let mut events = div().flex().items_center().gap(u(8.));
    for (i, name) in GIT_EVENTS.iter().enumerate() {
        if !store.read(cx).git_event_available(i) {
            events = events.child(inert_chip(format!("auto-ev-{i}"), name, git.events[i], window, cx));
            continue;
        }
        let s = store.clone();
        events = events.child(small_chip(format!("auto-ev-{i}"), name, git.events[i], move |_, cx| {
            s.update(cx, |s, cx| s.update_form(|f| f.git.events[i] = !f.git.events[i], cx))
        }, window, cx));
    }
    card(cx)
        .child(card_header("Git", Some("git-branch"), None, cx))
        .child(form_row("Repo", None, repo, false, cx))
        .child(form_row("Event", ev_err, events, false, cx))
        .child(form_row("Branches", br_err, value_field(&branches, 300., cx), true, cx))
}

fn email_card(store: &Entity<Store>, kind: TriggerKind, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let (address, from, subject, reply_as) = {
        let s = store.read(cx);
        (s.form.address.clone(), s.form.from.clone(), s.form.subject.clone(), s.form.reply_as.clone())
    };
    let err = store.read(cx).error(kind, Field::Address, cx);
    let s = store.clone();
    let change = Dropdown::new("auto-from", "Change")
        .options(names(&FROM_OPTIONS), pick_index(&FROM_OPTIONS, &from))
        .on_pick(move |i, _, cx| s.update(cx, |s, cx| s.update_form(|f| f.from = FROM_OPTIONS[i].into(), cx)));
    let from_el = div().flex().items_center().gap(u(14.)).child(label(from, Role::BODY, t.text2)).child(change);
    let s = store.clone();
    let reply = Dropdown::new("auto-reply", reply_as.clone())
        .options(names(&REPLY_AS), pick_index(&REPLY_AS, &reply_as))
        .on_pick(move |i, _, cx| s.update(cx, |s, cx| s.update_form(|f| f.reply_as = REPLY_AS[i].into(), cx)));
    card(cx)
        .child(card_header("Email", Some("mail"), None, cx))
        .child(form_row("Address", err, value_field(&address, 300., cx), false, cx))
        .child(form_row("From", None, from_el, false, cx))
        .child(form_row("Subject has", None, boxed_field(&subject, 240., false, cx), false, cx))
        .child(form_row("Reply as", None, reply, true, cx))
}

fn manual_card(store: &Entity<Store>, kind: TriggerKind, window: &mut Window, cx: &mut App) -> Div {
    let (m, input) = {
        let s = store.read(cx);
        (s.form.manual.clone(), s.form.input_label.clone())
    };
    let from_err = store.read(cx).error(kind, Field::RunFrom, cx);
    let in_err = store.read(cx).error(kind, Field::InputLabel, cx);
    let mut from = div().flex().items_center().gap(u(8.));
    for (i, name) in RUN_FROM.iter().enumerate() {
        let s = store.clone();
        from = from.child(small_chip(format!("auto-from-{i}"), name, m.from[i], move |_, cx| {
            s.update(cx, |s, cx| s.update_form(|f| f.manual.from[i] = !f.manual.from[i], cx))
        }, window, cx));
    }
    let s = store.clone();
    let ask = Toggle::new("auto-ask-input", m.ask_input).on_change(move |on, _, cx| s.update(cx, |s, cx| s.update_form(|f| f.manual.ask_input = on, cx)));
    card(cx)
        .child(card_header("Manual", Some("play"), None, cx))
        .child(form_row("Start from", from_err, from, false, cx))
        .child(form_row("Ask for input", None, ask, !m.ask_input, cx))
        .when(m.ask_input, |d| d.child(form_row("Input", in_err, boxed_field(&input, 240., in_err.is_some(), cx), true, cx)))
}

fn run_card(store: &Entity<Store>, kind: TriggerKind, cx: &mut App) -> Div {
    let (runner, prompt, sandbox, post_to, channels, runners, places) = {
        let s = store.read(cx);
        (s.form.runner.clone(), s.form.prompt.clone(), s.form.sandbox.clone(), s.form.post_to.clone(), s.channels.clone(), s.runners.clone(), s.sandboxes.clone())
    };
    let err = store.read(cx).error(kind, Field::Prompt, cx);
    let s = store.clone();
    let rs = runners.clone();
    let pilot = Dropdown::new("auto-pilot", runner.name())
        .lead(Lead::Runner(runner.clone()))
        .options(runners.iter().map(|r| (Lead::Runner(r.clone()), r.name())), runners.iter().position(|r| *r == runner))
        .on_pick(move |i, _, cx| {
            let r = rs[i].clone();
            s.update(cx, |s, cx| {
                s.update_form(
                    |f| {
                        if let Runner::Model(m) = &r {
                            f.agent = *m;
                        }
                        f.runner = r;
                    },
                    cx,
                )
            })
        });
    let s = store.clone();
    let sb = Dropdown::new("auto-sandbox", sandbox.clone())
        .lead(Lead::Icon(sandbox_icon(&sandbox)))
        .options(places.iter().map(|n| (Lead::Icon(sandbox_icon(n)), n.clone())), pick_index(&places, &sandbox))
        .on_pick(move |i, _, cx| {
            let place = places[i].to_string();
            s.update(cx, |s, cx| s.update_form(|f| f.sandbox = place, cx))
        });
    let s = store.clone();
    let ch = channels.clone();
    // None chosen (the person has no channel yet, or picked none): the field asks.
    let shown = if post_to.is_empty() { "Choose a channel".to_string() } else { nova_kit::typeface::channel_name(&post_to) };
    let post = Dropdown::new("auto-post", shown)
        .options(channels.iter().map(|c| (Lead::None, nova_kit::typeface::channel_name(c).into())), pick_index(&channels, &post_to))
        .on_pick(move |i, _, cx| {
            let c = ch[i].to_string();
            s.update(cx, |s, cx| s.update_form(|f| f.post_to = c, cx))
        });
    card(cx)
        .child(card_header("Run", Some("pilots"), None, cx))
        .child(form_row("Pilot", None, pilot, false, cx))
        .child(form_row("Prompt", err, value_field(&prompt, 440., cx), false, cx))
        .child(form_row("Computer", None, sb, false, cx))
        .child(form_row("Post results to", None, post, true, cx))
}

/// 311 "Icon picker popover": 330 wide under the icon button, the search input, then 8 columns of
/// 16 px icons in 38 px cells; the selected one has a 1 px text-1 tile.
fn picker(store: &Entity<Store>, kind: TriggerKind, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let t = cx.theme().clone();
    let (search, current) = {
        let s = store.read(cx);
        (s.icon_search.clone(), s.form.icon)
    };
    let query = search.read(cx).text().to_string();
    let found = search_icons(&query);
    let mut grid = div().mt(u(8.)).flex().flex_wrap();
    for name in found.iter().copied() {
        let id = ElementId::Name(format!("auto-icon-{name}").into());
        let hs = hover_state(id.clone(), window, cx);
        let h = hover_mix(&hs, window, cx);
        let on = name == current;
        let s = store.clone();
        grid = grid.child(
            div().w(u(38.5)).h(u(ICON_CELL_H)).flex().items_center().justify_center().child(
                div()
                    .id(id)
                    .debug_selector(move || format!("auto-icon-{name}"))
                    .size(u(34.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(u(nova_kit::units::radius::ROW))
                    .bg(if on { t.selected } else { mix(gpui::transparent_black(), t.hover, h) })
                    .cursor_pointer()
                    .on_hover(fade_listener(hs))
                    .on_click(move |_, window, cx| {
                        s.update(cx, |s, cx| {
                            s.set_icon(name, cx);
                            s.icon_search.update(cx, |f, cx| f.set_text("", cx));
                        });
                        go(&format!("new/{}", kind.slug()), window, cx);
                    })
                    .child(ic(name, 16., t.text1)),
            ),
        );
    }
    if found.is_empty() {
        grid = grid.child(div().w_full().h(u(ICON_EMPTY_H)).flex().items_center().justify_center().child(label("No icons", Role::SECONDARY, t.text3)));
    }
    let search_box = div()
        .h(u(ICON_SEARCH_H))
        .px(u(ICON_SEARCH_PAD_X))
        .gap(u(8.))
        .flex()
        .items_center()
        .rounded(u(nova_kit::units::radius::INPUT))
        .bg(t.fill)
        .child(icon("search", 12., t.text3))
        .child(div().flex_1().child(search.clone()));
    let close_kind = kind;
    popover(cx)
        .id("auto-icon-picker")
        .w(u(330.))
        .p(u(ICON_PICKER_PAD))
        .occlude()
        .on_mouse_down_out(move |_, window, cx| go(&format!("new/{}", close_kind.slug()), window, cx))
        .child(search_box)
        .child(grid)
}

fn name_card(store: &Entity<Store>, kind: TriggerKind, picker_open: bool, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let (icon_name, name) = {
        let s = store.read(cx);
        (s.form.icon, s.form.name.clone())
    };
    let err = store.read(cx).error(kind, Field::Name, cx);
    let path = if picker_open { format!("new/{}", kind.slug()) } else { format!("new/{}/icon", kind.slug()) };
    // The kit icon button is 28 square; the 44 well around it is the card's icon slot (311), kept by this wrapper.
    let icon_button = div()
        .relative()
        .flex_none()
        .size(u(ICON_WELL))
        .flex()
        .items_center()
        .justify_center()
        .child(Button::icon_only("auto-icon-button", icon_name).icon_size(20.).on_click(move |_, window, cx| {
            go(&path, window, cx);
        }))
        .when(picker_open, |d| {
            // 311: 14 right of the button and 20 below it. Placed, not anchored: it sits inside the
            // column, and `anchored` would snap it into every offscreen tile of a scene render.
            d.child(div().absolute().left(u(14.)).top(u(64.)).child(deferred(picker(store, kind, window, cx)).with_priority(nova_kit::units::layer::CARD)))
        });
    let input = div()
        .flex_1()
        .h(u(FORM_INPUT_H))
        .px(u(sp_8))
        .flex()
        .items_center()
        .gap(u(10.))
        .child(div().flex_1().child(name))
        .children(err.map(|e| label(e, Role::META, t.bad_text)));
    card(cx).px(u(sp_8)).py(u(FORM_NAME_PAD_Y)).flex().items_center().gap(u(12.)).child(icon_button).child(input)
}

pub fn page(store: &Entity<Store>, kind: TriggerKind, picker_open: bool, window: &mut Window, cx: &mut App) -> Page {
    let t = cx.theme().clone();
    let editing = store.read(cx).form.editing.clone();
    let available = store.read(cx).available(kind);
    // BRAND 16: the trigger is one kit segment; a kind this app cannot act on yet takes no click.
    let open: Vec<bool> = TriggerKind::ALL.iter().map(|k| store.read(cx).available(*k)).collect();
    let icons: Vec<&'static str> = TriggerKind::ALL.iter().map(|k| super::data::glyph(k.icon())).collect();
    let mut trigger = Segmented::view("auto-trigger", TriggerKind::ALL.map(|k| k.label()), TriggerKind::ALL.iter().position(|k| *k == kind).unwrap_or(0));
    // At 720 the five labels fit only without their icons (ui-r4: "Manual" ran past the column).
    if !super::widgets::narrow(720., window) {
        trigger = trigger.icons(&icons);
    }
    let trigger = trigger.on_change(move |i, w, cx| {
            if open[i] {
                go(&format!("new/{}", TriggerKind::ALL[i].slug()), w, cx)
            }
        });
    let chips = div().mt(u(sp_5)).flex().child(trigger);
    let trigger_card = match kind {
        _ if !available => card(cx)
            .child(card_header(kind.label(), Some(super::data::glyph(kind.icon())), None, cx))
            .child(div().debug_selector(|| "auto-not-available".into()).child(form_row("Not available yet", None, div(), true, cx))),
        TriggerKind::Schedule => schedule_card(store, kind, window, cx),
        TriggerKind::Webhook => webhook_card(store, kind, window, cx),
        TriggerKind::Git => git_card(store, kind, window, cx),
        TriggerKind::Email => email_card(store, kind, cx),
        TriggerKind::Manual => manual_card(store, kind, window, cx),
    };
    let children: Vec<AnyElement> = vec![
        name_card(store, kind, picker_open, window, cx).into_any_element(),
        div().mt(u(sp_8)).h(u(FORM_TRIGGER_LABEL_H)).flex().items_center().child(label("Trigger", Role::META, t.text3)).into_any_element(),
        chips.into_any_element(),
        div().mt(u(sp_7)).child(trigger_card).into_any_element(),
        div().mt(u(16.)).child(run_card(store, kind, cx)).into_any_element(),
    ];
    let s = store.clone();
    let cancel = Button::secondary("auto-cancel", "Cancel").on_click(move |_, window, cx| {
        let back = s.update(cx, |s, cx| s.cancel(cx));
        go(&back, window, cx);
    });
    let s = store.clone();
    let create = Button::new("auto-create", ButtonKind::Primary).label(if editing.is_some() { "Save" } else { "Create" });
    let create = match available {
        true => create.on_click(move |_, window, cx| {
            if let Some(id) = s.update(cx, |s, cx| s.create(kind, cx)) {
                go(&format!("detail/{id}"), window, cx);
            }
        }),
        false => create.disabled(),
    };
    let right = div().flex().items_center().gap(u(8.)).child(named("auto-cancel", cancel)).child(named("auto-create", create));
    let current = match &editing {
        Some(id) => store.read(cx).item(id).map(|a| a.name.clone()).unwrap_or_else(|| "New routine".into()),
        None => "New routine".into(),
    };
    Page {
        title: HeaderTitle::BreadcrumbBack("Routines".into(), current.into(), nova_shell::Route::Automations),
        right: Some(right.into_any_element()),
        body: column("auto-form", 720., 19.5, children).into_any_element(),
    }
}
