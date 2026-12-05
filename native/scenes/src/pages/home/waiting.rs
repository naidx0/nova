//! 404 Needs you (and the 401 card): items with their actions, then Asked earlier.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{canvas, div, relative, AnyElement, App, Bounds, Div, ElementId, Entity, InteractiveElement, IntoElement, ParentElement, Pixels, Point, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{card, dialog, hover_mix, hover_state, row_fade_listener, slot_out, Button};
use nova_kit::overlays::{self, Overlay};
use nova_kit::overlays::tooltip::Tooltip;
use nova_kit::icons::icon;
use nova_kit::motion::{self, ease, spring, Transition, Tween};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_4, sp_5};
use nova_kit::{u, ActiveTheme};

use super::data::{WaitAction, WaitItem};
use super::ui::{at_right, at_x, clipped, column, fit, go, home_card, home_head, hover_row, lead, meta_ink, row, NEEDS_GLYPH, PAD, ROW, TEXT_X};
use super::{update, HomeState, COLUMN, TOP};

// Heights and paddings by role (#1029), one name per place a design fixes a size.
const WAIT_DETAIL_MAX_H: f32 = 360.;

/// The Needs you card: `rows` of `row_h` (401: 56, 404: 64), the header count is `total`. With a `cap` the card
/// shows that many rows and a quiet "View N more" row that opens the rest in place. Drawn only while
/// something waits: an empty section is not drawn (minimal text, no "Nothing needs you").
pub fn waiting_card(rows: &[WaitItem], total: usize, row_h: f32, cap: Option<usize>, width: f32, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    // The count is a quiet pill beside the title's end, not a bare number.
    let count = (total > 0).then(|| div().flex().items_center().gap(u(sp_5)).child(div().debug_selector(|| "home-waiting-count".into()).child(nova_kit::controls::pill_tag(total.to_string(), None, cx))).into_any_element());
    let more = window.use_keyed_state("home-waiting-more", cx, |_, _| false);
    let open = *more.read(cx);
    let hidden = cap.map_or(0, |c| rows.len().saturating_sub(c));
    let rows = if hidden > 0 && !open { &rows[..rows.len() - hidden] } else { rows };
    let placed = window.use_keyed_state("home-waiting-placed", cx, Placed::new);
    let active = window.is_window_active();
    placed.update(cx, |p, _| p.frame(active, |id| rows.iter().any(|w| w.id == *id)));
    let mut c = home_card(cx).child(home_head("Needs you", Some(NEEDS_GLYPH), count, cx));
    let n = rows.len();
    let tail = hidden > 0;
    // Approve and reject: the Decision pills (#890: the main one blue, the others quiet, one height); a reject is the X that slots
    // out to the left of the row's actions on hover, never an x shown at rest. The actions always end at the card's pad
    // (ticket 529): the X reserves nothing at rest.
    for (i, w) in rows.iter().enumerate() {
        let hs = hover_state(ElementId::Name(format!("wait-row-{}", w.id).into()), window, cx);
        let mut actions = div().flex().items_center().gap(u(ACTION_GAP));
        let mut reject = None;
        for a in &w.actions {
            let id = ElementId::Name(format!("wait-{}-{}", w.id, a.id).into());
            let sel = format!("wait-{}-{}", w.id, a.id);
            let click = on_act(w.id.clone(), a.id.clone(), placed.clone(), |_| {});
            if is_reject(&a.id) {
                let x = Button::icon_only(id, "x").on_click(move |e, wnd, cx| {
                    cx.stop_propagation();
                    click(e, wnd, cx)
                });
                let tip = a.label.clone();
                reject = Some(div().id(ElementId::Name(format!("{sel}-tip").into())).debug_selector(move || sel).tooltip(Tooltip::text(tip)).child(x));
                continue;
            }
            if a.id.as_ref() == "open" && !a.primary {
                let b = Button::quiet_text(id, a.label.clone()).arrow().on_click(move |e, wnd, cx| {
                    cx.stop_propagation();
                    click(e, wnd, cx)
                });
                actions = actions.child(div().debug_selector(move || sel).child(b));
                continue;
            }
            let b = Button::decision(id, a.label.clone(), a.primary).in_list();
            actions = actions.child(div().debug_selector(move || sel).child(b.on_click(move |e, wnd, cx| {
                cx.stop_propagation();
                click(e, wnd, cx)
            })));
        }
        // The X takes room only while its row is hovered (or fading out), left of the actions.
        let shown = reject.is_some() && (hs.read(cx).target() > 0.5 || hover_mix(&hs, window, cx) > 0.001);
        if let Some(x) = reject.filter(|_| shown) {
            actions = div().flex().items_center().gap(u(ACTION_GAP)).child(slot_out(&hs, X_W, x, window, cx)).child(actions);
        }
        // A long title or place stops short of the buttons with an ellipsis.
        let beside = 24. + if shown { X_W + ACTION_GAP } else { 0. }
            + w.actions.iter().filter(|a| !is_reject(&a.id)).map(|a| a.label.len() as f32 * 8. + 36.).sum::<f32>();
        // 833: in a narrow card (the 720 px window) the two lines keep the row's width and the actions sit on a strip
        // under them, still ending at the card's pad.
        let (stacked, last) = (width < STACK_BELOW, i + 1 == n && !tail);
        let room = width - TEXT_X - PAD - if stacked { 0. } else { beside };
        let clip = |e: gpui::Div| clipped(e, room);
        let (title_sel, text_sel, place_sel, strip_sel) = (format!("wait-title-{}", w.id), format!("wait-text-{}", w.id), format!("wait-place-{}", w.id), format!("wait-strip-{}", w.id));
        let place = label(w.at.clone(), Role::META, meta_ink(&t)).debug_selector(move || place_sel);
        let item = w.clone();
        let line = row(row_h, last || stacked, &t)
            .child(lead(wait_glyph(w, nova_kit::icons::list_face(row_h), &t)))
            .child(at_x(TEXT_X).child(card::title_detail(
                clip(label(w.title.clone(), ROW, t.text1).debug_selector(move || text_sel)).debug_selector(move || title_sel),
                Some(match w.hint.clone() {
                    Some(h) => clip(place).id(ElementId::Name(format!("wait-at-{}", w.id).into())).tooltip(Tooltip::text(h)).into_any_element(),
                    None => clip(place).into_any_element(),
                }),
            )));
        let whole = if stacked {
            let strip = div().debug_selector(move || strip_sel).flex_none().h(u(STRIP_H)).pb(u(STRIP_PAD)).pr(u(PAD)).flex().items_center().justify_end().child(actions);
            let both = div().relative().w_full().flex_none().flex().flex_col().child(line).child(strip);
            if last { both } else { both.border_b(u(1.)).border_color(t.hairline) }
        } else {
            line.child(at_right(PAD).child(actions))
        };
        c = c.child(
            whole
                .id(ElementId::Name(format!("wait-row-{}", w.id).into()))
                .debug_selector({
                    let id = w.id.clone();
                    move || format!("wait-row-{id}")
                })
                .cursor_pointer()
                .on_hover(row_fade_listener(hs))
                // The row's detail: the whole text, where it waits and its actions (a button's click stays its own).
                .on_click(move |_, w, cx| detail(item.clone(), w, cx))
                .capture_any_mouse_down(on_press(&placed, &w.id))
                .child(probe(&placed, &w.id)),
        );
    }
    if tail {
        c = c.child(super::ui::view_more_row("home-waiting-more", hidden, open, &t, move |w, cx| {
            more.update(cx, |o, _| *o = !*o);
            w.refresh();
        }));
    }
    #[cfg(test)]
    let c = c.child(rv861::cover());
    c
}

/// 404's one row height: Needs you and Asked earlier rows match (#890).
const ROW_H: f32 = 64.0;
/// The gap between a row's actions (the spacing scale's 8) and the width of the X a hover reveals.
const ACTION_GAP: f32 = 8.0;
const X_W: f32 = 28.0;
/// A card narrower than this (half the column: the narrowest a two-column Control card gets) stacks a row's actions on a
/// strip under its two lines (833: Needs you at 720 px), so the title and the place are read whole.
const STACK_BELOW: f32 = COLUMN / 2.;
/// That strip: the row pill (28) and the space under it.
const STRIP_H: f32 = 40.0;
const STRIP_PAD: f32 = 12.0;

/// The detail sheet's id.
pub const DETAIL: &str = "wait-detail";
/// Why a linked computer's Allow did nothing: it was drawn where it is a moment ago (or the click brought the window
/// forward), or it was not a mouse click.
pub const JUST_SHOWN: &str = "That question just came into view. Read it, then click Allow.";
pub const CLICK_ALLOW: &str = "Click Allow to let it run.";
/// A friend's workspace invite's Join, held the same way.
pub const JOIN_JUST_SHOWN: &str = "That invite just came into view. Read it, then click Join.";
pub const CLICK_JOIN: &str = "Click Join to join it.";

/// Where each waiting row (or the open sheet) was drawn and since when (the kit's clock: the real one in the app, which
/// tests pin): a linked computer's Allow acts only [`super::real::FRESH_MS`] after that (review N1), and only while the
/// last frame drawn saw the window in front. The moment GPUI says the window came to the front, every row is forgotten,
/// not at its next frame: Windows draws only after the press that brought it there (review32 F1). A click is judged by
/// what its press found (`press`): Windows tells GPUI the window came to the front only after the press that brought
/// it there, and the window then draws in front while the button is held (review40). A row anything was drawn over
/// starts its clock again (`uncover`, 849).
#[derive(Default)]
struct Placed {
    active: bool,
    at: HashMap<SharedString, (Bounds<Pixels>, Instant)>,
    /// Each row's own hitbox, inserted after the row's parts: whatever blocks the pointer over it was drawn on top.
    hit: HashMap<SharedString, gpui::Hitbox>,
    /// The last left press on a row (or the sheet): on which, where, and whether GPUI had the window in front and that
    /// row settled as it went down.
    press: Option<(SharedString, Point<Pixels>, bool)>,
    _front: Option<gpui::Subscription>,
}

impl Placed {
    fn new(window: &mut Window, cx: &mut gpui::Context<Self>) -> Self {
        let front = cx.observe_window_activation(window, |p, window, _| {
            if window.is_window_active() {
                p.front();
            }
        });
        overlays::each_frame(cx.entity().downgrade(), window, Placed::uncover);
        Self { _front: Some(front), ..Self::default() }
    }

    /// The last frame drawn put something that takes the pointer over part of a row (a toast, a scrim, a menu's
    /// catcher), cut it or did not draw it: its clock starts again now. Fails closed: a row with no hitbox is covered.
    fn uncover(&mut self, window: &Window) {
        let now = nova_kit::motion::now();
        for (id, (_, t)) in self.at.iter_mut() {
            if self.hit.get(id).is_none_or(|h| h.is_covered(window)) {
                *t = now;
            }
        }
    }

    /// A frame starts: what it does not draw is forgotten.
    fn frame(&mut self, active: bool, drawn: impl Fn(&SharedString) -> bool) {
        self.active = active;
        self.at.retain(|id, _| drawn(id));
        self.hit.retain(|id, _| drawn(id));
    }

    /// The window came to the front: no row is settled until it is drawn there again, and no press made before counts.
    fn front(&mut self) {
        self.at.clear();
        self.press = None;
    }

    /// A left press goes down on `id` at `at`: whether its click may say Yes is decided now, not at its release.
    fn down(&mut self, id: &SharedString, at: Point<Pixels>, front: bool) {
        self.press = Some((id.clone(), at, front && settled_since(self.since(id))));
    }

    /// Whether `e` is the click of the last press, that press went down on `id` settled in a window in front, and the
    /// window is in front still as it is let go (`front`).
    fn pressed(&self, id: &str, e: &gpui::ClickEvent, front: bool) -> bool {
        let gpui::ClickEvent::Mouse(m) = e else { return false };
        front && self.press.as_ref().is_some_and(|(p, at, ok)| *ok && p == id && *at == m.down.position)
    }

    /// `id` drawn at `b` at `scale` device pixels per pixel: a new place starts its clock again. Places are compared in
    /// device pixels, as painted: layout puts the same row at 396.6667 on one frame and 396.66666 on the next at 1.5x
    /// (PR 861 round 3), which is no move at all.
    fn saw(&mut self, id: &SharedString, b: Bounds<Pixels>, scale: f32) {
        // Half toward zero, as GPUI snaps a quad's edges when it paints them.
        let snap = |v: Pixels| {
            let d = f32::from(v) * scale;
            (d.abs() - 0.5).ceil().copysign(d)
        };
        let device = |b: Bounds<Pixels>| [b.left(), b.top(), b.right(), b.bottom()].map(snap);
        if self.at.get(id).is_none_or(|(was, _)| device(*was) != device(b)) {
            self.at.insert(id.clone(), (b, nova_kit::motion::now()));
        }
    }

    /// Since when `id` is drawn where it is; never while the window is behind.
    fn since(&self, id: &str) -> Option<Instant> {
        self.at.get(id).filter(|_| self.active).map(|(_, t)| *t)
    }

    fn rect(&self, id: &str) -> Option<Bounds<Pixels>> {
        self.at.get(id).map(|(b, _)| *b)
    }
}

/// Notes what each left press on `id` finds as it goes down: in the capture phase, before the control under it.
fn on_press(placed: &Entity<Placed>, id: &SharedString) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static {
    let (placed, id) = (placed.clone(), id.clone());
    move |e, window, cx| {
        if e.button == gpui::MouseButton::Left {
            let front = window.is_window_active();
            placed.update(cx, |p, _| {
                p.uncover(window);
                p.down(&id, e.position, front)
            });
        }
    }
}

/// What the guard reads for the click `e` on `id`: since when it is drawn where it is (with nothing over it in the
/// last frame), whether its press found it settled in a window in front and the window is in front still, and where.
fn judged(placed: &Entity<Placed>, id: &str, e: &gpui::ClickEvent, window: &Window, cx: &mut App) -> (Option<Instant>, bool, Option<Bounds<Pixels>>) {
    placed.update(cx, |p, _| {
        p.uncover(window);
        (p.since(id), p.pressed(id, e, window.is_window_active()), p.rect(id))
    })
}

/// Whether something drawn where it is since `t` has stayed there [`super::real::FRESH_MS`] (the kit's clock).
fn settled_since(t: Option<Instant>) -> bool {
    t.is_some_and(|t| nova_kit::motion::now().saturating_duration_since(t) >= Duration::from_millis(super::real::FRESH_MS as u64))
}

/// An empty element over its parent, its last child, that tells `placed` where `id` is drawn and gives it a hitbox
/// of its own there, every frame it draws.
fn probe(placed: &Entity<Placed>, id: &SharedString) -> impl IntoElement {
    let (placed, id) = (placed.clone(), id.clone());
    let at = move |b, window: &mut Window, cx: &mut App| {
        let hit = window.insert_hitbox(b, gpui::HitboxBehavior::Normal);
        let scale = window.scale_factor();
        placed.update(cx, |p, _| {
            p.saw(&id, b, scale);
            p.hit.insert(id.clone(), hit);
        })
    };
    canvas(at, |_, _, _, _| {}).absolute().top_0().left_0().size_full()
}

/// A row's detail in a sheet: who asks, the one-line title, where and how long, the whole text it was cut from
/// (scrolls when long) and the store's reason, then the item's actions and Close.
pub fn detail(w: WaitItem, window: &mut Window, cx: &mut App) {
    // A waiting item's sheet closes when the item leaves (review N5); an answered-earlier one has none to leave.
    let waits = |id: &SharedString, cx: &App| cx.try_global::<HomeState>().is_some_and(|s| s.waiting.iter().any(|x| x.id == *id));
    let live = waits(&w.id, cx);
    let serial = overlays::opens() + 1;
    let sheet = Overlay::sheet(DETAIL, 96., 600., move |window, cx| {
        let placed = window.use_keyed_state(ElementId::NamedInteger("wait-detail-placed".into(), serial), cx, Placed::new);
        let active = window.is_window_active();
        placed.update(cx, |p, _| p.frame(active, |id| *id == w.id));
        if live && !waits(&w.id, cx) {
            window.defer(cx, move |window, cx| {
                if overlays::open_serial(cx) == serial {
                    overlays::close(window, cx);
                }
            });
        }
        let t = cx.theme().clone();
        // The one pop-up shell (`controls::dialog`): the item's primary pill first, its other actions as quiet pills
        // after it, one height and one shape; the x in the head closes it.
        use nova_kit::controls::card as kcard;
        let mut cells = Vec::new();
        for a in in_order(&w.actions) {
            let id = ElementId::Name(format!("wait-detail-{}", a.id).into());
            let sel = format!("wait-detail-{}", a.id);
            let click = on_act(w.id.clone(), a.id.clone(), placed.clone(), |_| {});
            let (item, act, at) = (w.id.clone(), a.id.clone(), placed.clone());
            let b = if a.primary { kcard::primary(id, a.label.clone()) } else { kcard::quiet(id, a.label.clone()) };
            cells.push((sel, b.on_click(move |e, wnd, cx| {
                let (since, pressed, near) = judged(&at, &item, e, wnd, cx);
                if acts(&item, &act, e, since, pressed, near, cx) {
                    overlays::close(wnd, cx);
                    click(e, wnd, cx)
                }
            })));
        }
        let actions = nova_kit::controls::card::decision_row_named("wait-detail-foot", cells);
        // The whole text once: the longer text it was cut from under the head, or else the title itself, wrapped.
        let longer = w.body.clone().filter(|b| *b != w.title);
        let title = label(w.title.clone(), dialog::TITLE, t.text1);
        let title = match longer {
            Some(_) => clipped(title, 500.),
            None => title.w(u(500.)).whitespace_normal(),
        };
        let body = longer.map(|text| {
            div()
                .id("wait-detail-body")
                .debug_selector(|| "wait-detail-body".into())
                .max_h(u(WAIT_DETAIL_MAX_H))
                .overflow_y_scroll()
                .text_size(u(Role::BODY.size))
                .line_height(u(nova_kit::typeface::line_of(Role::BODY)))
                .text_color(t.text1)
                .child(text)
        });
        div()
            .debug_selector(|| "wait-detail-root".into())
            .relative()
            .capture_any_mouse_down(on_press(&placed, &w.id))
            .p(u(dialog::PAD))
            .flex()
            .flex_col()
            .gap(u(dialog::GAP))
            .child(
                div()
                    .pr(u(dialog::CLOSE + dialog::CLOSE_INSET + sp_4 - dialog::PAD))
                    .flex()
                    .items_center()
                    .gap(u(sp_5))
                    .child(w.pilot.glyph(24., &t))
                    .child(kcard::title_detail(title.debug_selector(|| "wait-detail-title".into()), Some(label(w.at.clone(), Role::META, meta_ink(&t)))).min_w_0()),
            )
            .children(body)
            .children(w.hint.clone().map(|h| label(h, Role::META, meta_ink(&t))))
            .child(actions)
            .child(probe(&placed, &w.id))
            // The x last, so Tab reaches Allow and Deny first.
            .child(dialog::close("wait-detail-close"))
            .into_any_element()
    });
    overlays::open(sheet, window, cx);
}

/// Who asks, as a row draws it: a ticket that waits in the Factory with no Pilot or known model behind it shows the
/// Factory's own mark (our Factory icon for what waits in the Factory), never a default glyph.
pub fn wait_glyph(w: &WaitItem, size: f32, t: &nova_kit::Theme) -> AnyElement {
    let anonymous = match &w.pilot {
        super::ui::Who::Agent(m) => crate::pages::factory::data::provider_of(m).is_none(),
        _ => false,
    };
    if w.id.starts_with("ticket:") && anonymous {
        let sel = format!("wait-factory-{}", w.id);
        return div().size(u(size)).flex().items_center().justify_center().debug_selector(move || sel).child(icon("factory", size * 0.75, t.text2)).into_any_element();
    }
    w.pilot.glyph(size, t)
}

/// A waiting item's actions in a decision row's order: the main one first, then the others as the store gave them, so
/// an approval reads Approve, then Decline, as the transcript's card does (the store hands Deny or Decline first).
fn in_order(actions: &[WaitAction]) -> impl Iterator<Item = &WaitAction> {
    actions.iter().filter(|a| a.primary).chain(actions.iter().filter(|a| !a.primary))
}

/// The actions that turn something down: drawn as the X a row's hover reveals.
fn is_reject(action: &str) -> bool {
    matches!(action, "decline" | "dismiss" | "deny")
}

/// Whether a click acts on a waiting item: never the second click of a double click (it lands on whatever row moved
/// up under the pointer, review F2). A linked computer's Allow takes a mouse click only (Enter or Space on a button
/// that took focus, or a touch, is no Yes, review F1), never the click that brings the window to the front, and only
/// [`super::real::FRESH_MS`] after its row or sheet was drawn where it is (`placed`, review N1), when its press went
/// down on it already settled in a window GPUI had in front and the window is in front still (`pressed`, review40); a
/// refused one says why in a toast (review N7) that never covers the row or sheet it was on (`near`, review32 F5).
/// A friend's workspace invite's Join is held the same way: it can come up under the pointer between two answers.
fn acts(item: &str, action: &str, e: &gpui::ClickEvent, placed: Option<Instant>, pressed: bool, near: Option<Bounds<Pixels>>, cx: &mut App) -> bool {
    if e.click_count() > 1 {
        return false;
    }
    let (just, click) = match (item.split_once(':').map(|(k, _)| k), action) {
        (Some("device"), "allow") => (JUST_SHOWN, CLICK_ALLOW),
        (Some("ws"), "join") => (JOIN_JUST_SHOWN, CLICK_JOIN),
        _ => return true,
    };
    let settled = pressed && settled_since(placed);
    let why = match e {
        gpui::ClickEvent::Mouse(_) if settled && !e.first_focus() => return true,
        gpui::ClickEvent::Mouse(_) => just,
        _ => click,
    };
    let toast = overlays::Toast::info(why);
    let toast = match near {
        Some(b) => toast.clear_of(overlays::to_layer(b, cx)),
        None => toast,
    };
    overlays::toast(toast, cx);
    false
}

/// A waiting item's action: through the store on the person's data, else on the sample. `decided` runs as a click gets
/// past the guard, before the answer (the deck's card swipes out).
fn on_act(item: SharedString, action: SharedString, placed: Entity<Placed>, decided: impl Fn(&mut App) + 'static) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    move |e, window, cx| {
        let (since, pressed, near) = judged(&placed, &item, e, window, cx);
        if !acts(&item, &action, e, since, pressed, near, cx) {
            return;
        }
        decided(cx);
        answer(&item, &action, window, cx);
    }
}

/// Answers `item` with `action`: on the person's store through the back end, else on the sample. A click reaches it
/// past the click guard; a key on the focused deck card reaches it directly (a key never lands on a moving target).
fn answer(item: &str, action: &str, window: &mut Window, cx: &mut App) {
    #[cfg(test)]
    rv861::ANSWERED.with(|c| c.set(c.get() + 1));
    if let Some(b) = super::backend::back(cx).filter(|_| cx.try_global::<HomeState>().is_some_and(|s| s.real)) {
        return super::real::act(&b, item, action, window, cx);
    }
    let mut to = None;
    update(window, cx, |s| to = s.act(item, action));
    if let Some(route) = to {
        if route == nova_shell::Route::Factory {
            crate::pages::factory::open(crate::pages::factory::data::SIGNUP_FORM, window, cx);
        } else {
            go(route, window, cx);
        }
    }
}

fn asked_card(s: &HomeState, width: f32, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let mut c = home_card(cx).child(home_head("Asked earlier", None, None, cx));
    let n = s.asked.len();
    for (i, a) in s.asked.iter().enumerate() {
        // The answer keeps its place at the right; the title takes the room left of it and ends in an ellipsis.
        let answer = (a.answer.chars().count() as f32 * 6.6 + 4.).min(180.);
        let room = width - TEXT_X - PAD - answer - 24.;
        let sel = format!("asked-title-{i}");
        let (title, body) = (a.title.clone(), a.body.clone());
        let item = WaitItem {
            id: format!("asked-{i}").into(),
            kind: super::data::WaitKind::Other,
            pilot: a.pilot.clone(),
            title: title.clone().into(),
            at: a.answer.clone().into(),
            actions: vec![],
            hint: None,
            trend: None,
            body: body.map(Into::into),
        };
        c = c.child(
            hover_row(format!("asked-{i}"), ROW_H, i + 1 == n, false, window, cx)
                .debug_selector(move || format!("asked-row-{i}"))
                .on_click(move |_, w, cx| detail(item.clone(), w, cx))
                .child(lead(a.pilot.glyph(nova_kit::icons::list_face(ROW_H), &t)))
                .child(at_x(TEXT_X).child(clipped(label(title, ROW, t.text1), room).debug_selector(move || sel)))
                .child(at_right(PAD).child(clipped(label(a.answer.clone(), Role::META, meta_ink(&t)), answer).justify_end().debug_selector(move || format!("asked-answer-{i}")))),
        );
    }
    c
}

/// Mission Control's Needs you (1048): the full list, what the person answered, then the running work and the
/// controls, whose Advanced row starts folded.
/// Home's Needs you (docs/sidebar-clean-plan.md slice 1): the waiting card under the start box, only while something
/// waits, so a quiet Home is the start page alone.
pub fn on_home(s: &HomeState, window: &mut Window, cx: &mut App) -> Option<Div> {
    (!s.waiting.is_empty()).then(|| deck(&s.waiting, s.autonomy(), window, cx))
}

/// What Home shows under the start box while nothing waits, since then the deck that carries the switch never shows: the
/// switch, on or off, and one line under it saying what that means.
pub fn quiet_on_home(s: &HomeState, cx: &App) -> Option<Div> {
    let t = cx.theme();
    let on = s.autonomy();
    let line = if on {
        label(PILOTS_DECIDE_EMPTY, Role::META, meta_ink(t)).debug_selector(|| "home-pilots-decide-empty".into())
    } else {
        label(PILOTS_DECIDE_OFF, Role::META, meta_ink(t)).debug_selector(|| "home-pilots-decide-off".into())
    };
    // The switch first and one line under it in both states, so it stays where it is when it turns.
    s.waiting.is_empty().then(|| div().flex().flex_col().items_center().gap(u(sp_4)).child(pilots_decide_switch(on, t)).child(line))
}

/// One switch sets every Pilot's default mode. It says what it does (a bare Autonomy tag did not): on, Pilots answer
/// their own approvals and nothing asks.
fn pilots_decide_switch(autonomy: bool, t: &nova_kit::Theme) -> gpui::Stateful<Div> {
    div()
        .id("home-pilots-decide")
        .debug_selector(|| "home-pilots-decide".into())
        .tooltip(Tooltip::text(PILOTS_DECIDE_TIP))
        .flex()
        .items_center()
        .gap(u(sp_4))
        .child(label(PILOTS_DECIDE, Role::META, meta_ink(t)))
        .child(div().debug_selector(|| "home-autonomy".into()).child(nova_kit::controls::Toggle::new("home-autonomy", autonomy).on_change(super::set_autonomy)))
}

/// The Needs you head's switch (every Pilot on Full access): its label, its hover line, and what Home says in the deck's
/// place while it is on and nothing waits.
pub const PILOTS_DECIDE: &str = "Pilots decide";
pub const PILOTS_DECIDE_TIP: &str = "Pilots answer their own approvals and never stop to ask you.";
pub const PILOTS_DECIDE_EMPTY: &str = "Pilots act on their own.";
pub const PILOTS_DECIDE_OFF: &str = "Each Pilot follows its own permission.";

/// The deck's space between its parts, and its actions' height (BRAND 6: 16 inside a card).
const DECK_GAP: f32 = 16.;

/// How a decided deck card leaves and the next one comes up (a swipe
/// that gets each decided card out of the way). The decided card goes off whole, on its own card surface over the deck, on
/// the kit's swipe spring and a little past the card, so it is off before the spring rests. The next card comes up from
/// the stack [`motion::SWIPE_RISE_AFTER`] later, once the decided one is [`DECK_CLEAR`] of the way off: `DECK_RISE` below its
/// place, `DECK_INSET` of its width in at each side (GPUI scales no element: about 0.97 of its size) and unseen, to its
/// place, its size and whole on [`ease::STEP`].
const DECK_TRAVEL: f32 = 1.06;
pub(super) const DECK_RISE: f32 = 8.;
const DECK_INSET: f32 = 0.015;
/// The next card starts up [`motion::SWIPE_RISE_AFTER`] in: by then the decided card is past this share of the way off (the
/// swipe spring's 80 ms is 0.42 of [`DECK_TRAVEL`]), so nothing of the two shows over the other at partial opacity.
#[cfg(test)]
const DECK_CLEAR: f32 = 0.4;
/// How far off its place a leaving card is when its own outline is whole: at its place it is the card it was, with no
/// second outline drawn over the deck's.
const DECK_LIFT: f32 = 0.06;

/// Which way a decided deck card leaves: the main action to the right, the other to the left, Later down into the stack.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Right,
    Left,
    Down,
}

/// Where a deck card is drawn: across by `x` and down by `down` of the deck's size, `y` px below its place, `inset` of
/// the deck's width in at each side, what it shows at `fade`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    x: f32,
    down: f32,
    y: f32,
    inset: f32,
    fade: f32,
}

impl Place {
    const REST: Place = Place { x: 0., down: 0., y: 0., inset: 0., fade: 1. };

    /// The next card `p` of the way up from the stack.
    fn rising(p: f32) -> Place {
        Place { y: DECK_RISE * (1. - p), inset: DECK_INSET * (1. - p), fade: p, ..Place::REST }
    }
}

/// A decided card on its way out: what it showed, which way it goes on the swipe spring, and the rest of its pose, which
/// a card decided while it came up finishes on its way out (it leaves from where it stood, never jumping).
struct Leaving {
    item: WaitItem,
    way: Way,
    go: Transition,
    y: Tween,
    inset: Tween,
    fade: Tween,
}

impl Leaving {
    fn new(item: WaitItem, way: Way, from: Place) -> Self {
        let settle = |v: f32, to: f32| {
            let mut t = Tween::new(v);
            t.to(to, ease::REVEAL.dur, ease::REVEAL.curve);
            t
        };
        Self { item, way, go: Transition::spring(spring::SWIPE), y: settle(from.y, 0.), inset: settle(from.inset, 0.), fade: settle(from.fade, 1.) }
    }

    fn pose(&self) -> Place {
        let off = DECK_TRAVEL * self.go.progress();
        let (x, down) = match self.way {
            Way::Right => (off, 0.),
            Way::Left => (-off, 0.),
            Way::Down => (0., off),
        };
        Place { x, down, y: self.y.value(), inset: self.inset.value(), fade: self.fade.value() }
    }
}

/// The deck's motion: the decided cards still leaving, the card on top coming up, and the place and count the head
/// showed as the first of them was decided, which it keeps showing until the card on top settles.
struct Swipe {
    out: Vec<Leaving>,
    rise: Option<Transition>,
    held: Option<(usize, usize)>,
}

/// A frame's pose of the card on top, the poses of the cards still leaving, and the place and count to show.
type Poses = (Place, Vec<(WaitItem, Place)>, Option<(usize, usize)>);

impl Swipe {
    fn new() -> Self {
        Self { out: Vec::new(), rise: None, held: None }
    }

    fn top(&self) -> Place {
        self.rise.map_or(Place::REST, |r| Place::rising(r.progress().clamp(0., 1.)))
    }

    /// `item`, shown at place and count `shown`, was decided: it leaves `way` from where it stands and the next card
    /// comes up after it. Under reduced motion all of it lands at once, an instant swap.
    fn decide(&mut self, item: WaitItem, way: Way, shown: (usize, usize), reduce: bool) {
        if reduce {
            *self = Self::new();
            return;
        }
        let from = self.top();
        self.out.push(Leaving::new(item, way, from));
        self.rise = Some(Transition::start_delayed(ease::STEP, motion::SWIPE_RISE_AFTER));
        self.held.get_or_insert(shown);
    }

    /// This frame's pose of the card on top, the poses of the cards still leaving (first decided first), and the place
    /// and count to show while they move; what has finished is let go.
    fn frame(&mut self) -> Poses {
        self.out.retain(|l| l.go.active());
        if self.rise.is_some_and(|r| !r.active()) {
            self.rise = None;
        }
        if !self.moving() {
            self.held = None;
        }
        (self.top(), self.out.iter().map(|l| (l.item.clone(), l.pose())).collect(), self.held)
    }

    fn moving(&self) -> bool {
        self.rise.is_some() || !self.out.is_empty()
    }
}

fn swipe_out(swipe: &Entity<Swipe>, card: &WaitItem, way: Way, shown: (usize, usize), cx: &mut App) {
    let reduce = cx.reduce_motion();
    swipe.update(cx, |s, _| s.decide(card.clone(), way, shown, reduce));
}

/// A deck card's ask (the asker's face and name over the ask, its status when it says more) and its body. Only the card
/// on top carries the deck's names: a card on its way out is never read as the one shown. A `moving` card draws its
/// face in place, so the face rises and fades with it.
fn deck_face(w: &WaitItem, top: bool, moving: bool, t: &nova_kit::Theme, cx: &App) -> (Div, Option<Div>) {
    let name = move |s: &str| if top { format!("home-deck-{s}") } else { format!("home-deck-gone-{s}") };
    let (face, who, ask, status, trend) = (name("face"), name("who"), name(&format!("ask-{}", w.id)), name("status"), name("trend"));
    let st = deck_status(&w.kind, t);
    let ask = div()
        .flex()
        .items_start()
        .gap(u(sp_5))
        .child(div().flex_none().debug_selector(move || face).child(if moving {
            motion::in_place(|| wait_glyph(w, nova_kit::icons::list_face(f32::INFINITY), t))
        } else {
            wait_glyph(w, nova_kit::icons::list_face(f32::INFINITY), t)
        }))
        .child(div().flex_1().min_w_0().child(match w.is_invite() {
            // The ask names the friend; under it, the notice its Join is the yes to, said before the yes.
            true => card::title_detail(
                label(w.title.clone(), Role::NAME, t.text1).whitespace_normal().debug_selector(move || ask),
                Some(label(w.at.clone(), ROW, t.text2).whitespace_normal().debug_selector(move || who).into_any_element()),
            ),
            false => card::title_detail(
                label(w.pilot.name(), Role::NAME, t.text1).debug_selector(move || who),
                Some(label(w.title.clone(), ROW, t.text1).debug_selector(move || ask).into_any_element()),
            ),
        }))
        // ui-r4 #15: under the "Needs you" head a card wears its status only when it says more ("Done").
        .children(st.2.then(|| div().flex_none().debug_selector(move || status).child(nova_kit::controls::pill_dot(st.0, st.1, cx))));
    // A card's own body (Generated UI's themed chart block) sits between the ask and the actions.
    let body = w.trend.as_ref().map(|d| div().pt(u(DECK_GAP)).debug_selector(move || trend).child(crate::pages::surfaces::doc::trend_figure(d, t)));
    (ask, body)
}

/// A decided card drawn where its swipe has it: whole, on its own card surface that covers what is under it (the card
/// coming up), with its ask and its actions, none of which takes a click or lets one through to the card under it.
fn leaving(k: usize, w: &WaitItem, at: Place, t: &nova_kit::Theme, cx: &App) -> Div {
    let (ask, body) = deck_face(w, false, true, t, cx);
    let tag = format!("home-deck-gone-{k}");
    let names = in_order(&w.actions).map(|a| (a.id.to_string(), a.label.clone(), a.primary)).chain([("later".to_string(), "Later".into(), false)]);
    let cells: Vec<(String, Button)> = names.map(|(id, text, primary)| (format!("{tag}-{id}"), Button::decision(ElementId::Name(format!("{tag}-{id}").into()), text, primary))).collect();
    let lift = ((at.x.abs() + at.down) / DECK_LIFT).min(1.);
    let face = div()
        .relative()
        .top(u(at.y))
        .mx(relative(at.inset))
        .px(u(PAD))
        .pt(u(DECK_GAP))
        .pb(u(PAD))
        .flex()
        .flex_col()
        .gap(u(DECK_GAP))
        .opacity(at.fade)
        .child(ask)
        .children(body)
        .child(card::decision_row_named(&format!("{tag}-foot"), cells));
    div()
        .absolute()
        .top(relative(at.down))
        .left(relative(at.x))
        .size_full()
        .child(home_card(cx).size_full().bg(t.bg).border_color(t.border_card.opacity(lift)).occlude().debug_selector(move || tag).child(face))
}

/// Home's Needs you as a deck (Fable's home digest, Nov 24 2026, slice 1): one waiting ask at a time in one kit card,
/// "1 of N" at the head's right (its only count: ui-r4 #15), the asker's face (20) and name over the ask, its actions with the main one filled,
/// and Later, a grey pill at the far right, which moves to the next ask and leaves this one waiting. "See all" under
/// the card still opens the whole list. Slice 4: the focused card takes Y (the main action), N (the other one) and S
/// (Later), with no legend; the keys reach only the focused card, so a Y typed in the box types a letter. The head
/// shows no cost (it is not relevant to the person).
fn deck(rows: &[WaitItem], autonomy: bool, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let n = rows.len();
    let at_state = window.use_keyed_state("home-deck-at", cx, |_, _| 0usize);
    let at = *at_state.read(cx) % n;
    let w = &rows[at];
    let placed = window.use_keyed_state("home-waiting-placed", cx, Placed::new);
    let active = window.is_window_active();
    placed.update(cx, |p, _| p.frame(active, |id| *id == w.id));
    // The card on top comes up into its place while the decided ones leave over it, frames coming while any moves; the
    // head keeps the place and count it showed until the card on top settles.
    let swipe = window.use_keyed_state("home-deck-swipe", cx, |_, _| Swipe::new());
    let (pose, gone, held) = swipe.update(cx, |s, _| s.frame());
    if swipe.read(cx).moving() {
        window.request_animation_frame();
    }
    let shown = held.unwrap_or((at, n));
    let page = label(format!("{} of {}", shown.0 + 1, shown.1), Role::META, meta_ink(&t)).debug_selector(|| "home-deck-page".into());
    let switch = pilots_decide_switch(autonomy, &t);
    let right = div().flex().items_center().gap(u(sp_5)).child(switch).child(page).into_any_element();
    let focus = window.use_keyed_state("home-deck-focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let keys = {
        let card = w.clone();
        let main = w.actions.iter().find(|a| a.primary).map(|a| a.id.to_string());
        let other = w.actions.iter().find(|a| !a.primary).map(|a| a.id.to_string());
        let (next, swipe) = (at_state.clone(), swipe.clone());
        move |ev: &gpui::KeyDownEvent, window: &mut Window, cx: &mut App| {
            let m = &ev.keystroke.modifiers;
            if m.control || m.platform || m.alt || m.function {
                return;
            }
            let (action, way) = match ev.keystroke.key.as_str() {
                // An invite is joined by a click on Join only, as `acts` holds it, never by a key.
                "y" if card.is_invite() => {
                    overlays::toast(overlays::Toast::info(CLICK_JOIN), cx);
                    return cx.stop_propagation();
                }
                "y" => (main.clone(), Way::Right),
                "n" => (other.clone(), Way::Left),
                "s" => {
                    swipe_out(&swipe, &card, Way::Down, shown, cx);
                    next.update(cx, |i, _| *i += 1);
                    window.refresh();
                    return cx.stop_propagation();
                }
                _ => return,
            };
            if let Some(a) = action {
                cx.stop_propagation();
                swipe_out(&swipe, &card, way, shown, cx);
                answer(&card.id, &a, window, cx);
            }
        }
    };
    // The deck's decisions and Later stretch to fill the row, the main one first; Later stays last, at the far
    // right.
    let mut cells: Vec<(String, Button)> = Vec::new();
    for a in in_order(&w.actions) {
        let (out, card, way) = (swipe.clone(), w.clone(), if a.primary { Way::Right } else { Way::Left });
        let click = on_act(w.id.clone(), a.id.clone(), placed.clone(), move |cx| swipe_out(&out, &card, way, shown, cx));
        let b = Button::decision(ElementId::Name(format!("deck-{}-{}", w.id, a.id).into()), a.label.clone(), a.primary).on_click(move |e, wnd, cx| {
            cx.stop_propagation();
            click(e, wnd, cx)
        });
        cells.push((format!("deck-{}", a.id), b));
    }
    let (next, out, card) = (at_state.clone(), swipe.clone(), w.clone());
    let later = Button::decision("deck-later-btn", "Later", false).on_click(move |_, wnd, cx| {
        cx.stop_propagation();
        swipe_out(&out, &card, Way::Down, shown, cx);
        next.update(cx, |i, _| *i += 1);
        wnd.refresh();
    });
    let (ask, body) = deck_face(w, true, pose != Place::REST, &t, cx);
    cells.push(("home-deck-later".to_string(), later));
    let foot = card::decision_row_named("home-deck-foot", cells);
    let top = div().relative().top(u(pose.y)).mx(relative(pose.inset)).opacity(pose.fade).flex().flex_col().gap(u(DECK_GAP)).child(ask).children(body).child(foot);
    // The first decided stays in front of the ones decided after it, as it was in the stack.
    let gone: Vec<Div> = gone.iter().enumerate().rev().map(|(k, (item, at))| leaving(k, item, *at, &t, cx)).collect();
    // The cards behind show as edges under this one, two at most. An edge the stack no longer has folds
    // away as the next card comes up out of it, so nothing under the deck (or the start box over it) jumps.
    let (had, has) = (shown.1.saturating_sub(1).min(2), n.saturating_sub(1).min(2));
    let edges = (1..=had).map(|k| {
        let keep = if k > has { 1. - pose.fade } else { 1. };
        div()
            .debug_selector(move || format!("home-deck-edge-{k}"))
            .mx(u(DECK_EDGE_IN * k as f32))
            .h(u(DECK_EDGE_H * keep))
            .border_b(nova_kit::units::hair(1.))
            .border_l(nova_kit::units::hair(1.))
            .border_r(nova_kit::units::hair(1.))
            .border_color(t.border_card.opacity(keep))
            .rounded_b(u(nova_kit::units::radius::GROUP))
    });
    let front = home_card(cx)
        .child(home_head("Needs you", Some(NEEDS_GLYPH), Some(right), cx))
        .child(
            // The rows' click guard holds here too: a linked computer's Allow settles where it is drawn before it acts.
            div()
                .id(ElementId::Name(format!("home-deck-{}", w.id).into()))
                .debug_selector(|| "home-deck".into())
                .relative()
                .overflow_hidden()
                .px(u(PAD))
                .pt(u(DECK_GAP))
                .pb(u(PAD))
                .flex()
                .flex_col()
                .track_focus(&focus)
                .on_key_down(keys)
                .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| window.focus(&focus, cx))
                .capture_any_mouse_down(on_press(&placed, &w.id))
                .child(top)
                .children(gone)
                .child(probe(&placed, &w.id)),
        );
    div().flex().flex_col().child(front).children(edges)
}

/// How far each edge behind the deck steps in from the one above it, and how much of it shows.
const DECK_EDGE_IN: f32 = 10.;
const DECK_EDGE_H: f32 = 6.;

/// The deck card's status marker (our tokens only; BRAND keeps peach out of the product): what the
/// asker's work is at. A merge or a draft waits on finished work ("Done", `ok`); anything else waits on the person
/// ("Needs you", the signal).
/// A deck card's status, and whether it says more than the "Needs you" head it sits under.
fn deck_status(kind: &super::data::WaitKind, t: &nova_kit::Theme) -> (&'static str, gpui::Hsla, bool) {
    use super::data::WaitKind;
    match kind {
        WaitKind::Merge | WaitKind::Draft => ("Done", t.ok, true),
        WaitKind::Approval | WaitKind::Other => ("Needs you", t.signal, false),
    }
}

pub fn body(s: &HomeState, window: &mut Window, cx: &mut App) -> AnyElement {
    let width = fit(COLUMN);
    // Five at a time, the rest behind a quiet "View N more" that opens them in place.
    let mut parts = Vec::new();
    if !s.waiting.is_empty() {
        parts.push(waiting_card(&s.waiting, s.waiting.len(), ROW_H, Some(super::ui::LIST_CAP), width, window, cx).into_any_element());
    }
    if !s.asked.is_empty() {
        parts.push(asked_card(s, width, window, cx).into_any_element());
    }
    parts.extend(super::control::parts(s, width, window, cx));
    column("home-waiting", width, TOP, parts).into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, TestAppContext};
    use nova_shell::{Chrome, Route};

    use super::super::HomeState;

    /// Five tickets at a time: the overview's Waiting list shows five rows and a quiet
    /// "View 3 more" that opens the rest in place.
    #[gpui::test]
    fn the_waiting_list_shows_five_rows_and_view_more_opens_the_rest(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::Waiting), Chrome::Mac));
        cx.run_until_parked();
        cx.update(|w, cx| {
            super::update(w, cx, |s| {
                let base = s.waiting[0].clone();
                s.waiting.truncate(1);
                for k in 1..8 {
                    let mut it = base.clone();
                    it.id = format!("more-{k}").into();
                    s.waiting.push(it);
                }
            })
        });
        cx.run_until_parked();
        let ids: Vec<String> = cx.update(|_, cx| cx.global::<HomeState>().waiting.iter().map(|w| w.id.to_string()).collect());
        let shown = |cx: &mut gpui::VisualTestContext| ids.iter().filter(|id| cx.debug_bounds(Box::leak(format!("wait-row-{id}").into_boxed_str())).is_some()).count();
        assert_eq!(shown(cx), 5, "five rows");
        let more = cx.debug_bounds("home-waiting-more").expect("a View 3 more row");
        cx.simulate_click(more.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(shown(cx), 8, "the click shows all eight");
    }

    /// An Open action on a Waiting row is the kit's quiet text button (#1029) with its trailing open arrow back, quieter
    /// than the 28 px pills beside it.
    #[gpui::test]
    fn a_waiting_rows_open_is_a_kit_text_button(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::Waiting), Chrome::Mac));
        cx.run_until_parked();
        let id = cx.update(|_, cx| cx.global::<HomeState>().waiting.iter().find(|w| w.actions.iter().any(|a| a.id.as_ref() == "open")).map(|w| w.id.to_string())).expect("a row with Open");
        let sel: &'static str = Box::leak(format!("wait-{id}-open").into_boxed_str());
        let open = cx.debug_bounds(sel).expect("Open is drawn");
        let part = |cx: &mut gpui::VisualTestContext, p: &str| cx.debug_bounds(Box::leak(format!("{sel}-{p}").into_boxed_str())).unwrap_or_else(|| panic!("Open's {p}"));
        let (word, arrow) = (part(cx, "label"), part(cx, "arrow"));
        assert!(open.contains(&arrow.center()) && arrow.left() > word.right(), "the arrow trails the word, inside Open: {word:?} {arrow:?}");
        assert!(f32::from(open.size.height) / f32::from(nova_kit::units::u(1.)) < nova_kit::controls::PillSize::Small.height(), "quieter than the 28 px pills: {open:?}");
    }

    fn hover_past_fade(sel: &'static str, cx: &mut gpui::VisualTestContext) {
        let row = cx.debug_bounds(sel).expect("the row");
        let t0 = std::time::Instant::now();
        nova_kit::motion::set_virtual_now(Some(t0));
        cx.simulate_mouse_move(row.center(), None, Modifiers::none());
        cx.run_until_parked();
        nova_kit::motion::set_virtual_now(Some(t0 + nova_kit::motion::HOVER * 4));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
    }

    /// #890 (approvals sat a little pushed off): at 1404 and 720 px, Needs you and Asked earlier rows share one left
    /// edge, width, height and title x; every action is a 36 px Decision pill that hugs its label (or the Open link),
    /// centred on its row; the last action and an earlier answer end on one right edge.
    #[gpui::test]
    fn needs_you_and_asked_earlier_share_one_grid_at_1404_and_720(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let route = super::super::scene(super::super::Preset::Waiting);
        let (_v, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, Chrome::Mac));
        let s = cx.update(|_, cx| cx.global::<HomeState>().clone());
        assert!(s.waiting.len() >= 2 && s.asked.len() >= 2, "both cards have rows");
        let b = |cx: &mut gpui::VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{sel} drawn"));
        for w in [1404., 720.] {
            cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(900.)));
            cx.run_until_parked();
            // 833: at 720 a Needs you row's actions sit on a strip under its two lines, so the row is that much taller.
            let strip = |cx: &mut gpui::VisualTestContext, id: &str| cx.debug_bounds(Box::leak(format!("wait-strip-{id}").into_boxed_str()));
            let mut rows: Vec<(String, gpui::Bounds<gpui::Pixels>, f32, f32)> = vec![];
            for it in &s.waiting {
                let under = strip(cx, &it.id);
                assert_eq!(under.is_some(), w == 720., "{w}: {} stacks only in the narrow card", it.id);
                let tall = super::ROW_H + if under.is_some() { super::STRIP_H } else { 0. };
                rows.push((format!("wait-row-{}", it.id), b(cx, format!("wait-row-{}", it.id)), f32::from(b(cx, format!("wait-title-{}", it.id)).left()), tall));
            }
            for i in 0..s.asked.len() {
                rows.push((format!("asked-row-{i}"), b(cx, format!("asked-row-{i}")), f32::from(b(cx, format!("asked-title-{i}")).left()), super::ROW_H));
            }
            let (_, first, x, _) = rows[0].clone();
            for (id, r, tx, tall) in &rows {
                assert_eq!((r.left(), r.size.width), (first.left(), first.size.width), "{w}: {id} shares the left edge and width");
                assert!((f32::from(r.size.height) - tall).abs() <= 1., "{w}: {id} is {} tall, not {tall}", f32::from(r.size.height));
                assert!((tx - x).abs() < 0.5, "{w}: {id}'s title at {tx}, not {x}");
            }
            let edge = f32::from(b(cx, "asked-answer-0".into()).right());
            for it in &s.waiting {
                let row = b(cx, format!("wait-row-{}", it.id));
                let mut right = 0f32;
                for a in it.actions.iter().filter(|a| !super::is_reject(&a.id)) {
                    let ab = b(cx, format!("wait-{}-{}", it.id, a.id));
                    if a.id.as_ref() != "open" {
                        let small = nova_kit::controls::PillSize::Small;
                        assert!((f32::from(ab.size.height) - small.height()).abs() < 0.5, "{w}: {} {} is the row pill (28): {ab:?}", it.id, a.id);
                        // Hugs its label: its padding either side plus the label (15 px text at 600, Good Company BRAND 16:
                        // under 10 px a glyph), no least width.
                        let most = 2. * small.padding() + 10. * a.label.chars().count() as f32;
                        assert!(f32::from(ab.size.width) <= most, "{w}: {} {} hugs its label in a list row ({most}): {ab:?}", it.id, a.id);
                    }
                    let cy = strip(cx, &it.id).map_or(row.center().y, |s| s.top() + gpui::px((super::STRIP_H - super::STRIP_PAD) / 2.));
                    assert!(f32::from(ab.center().y - cy).abs() <= 1., "{w}: {} {} sits on the row's centre (its strip's when stacked)", it.id, a.id);
                    right = right.max(f32::from(ab.right()));
                }
                assert!((right - edge).abs() <= 1., "{w}: {} ends at {right}, the answers at {edge}", it.id);
            }
        }
    }

    /// 833: in the 720 px minimum window every Needs you row (the sample's three, and a linked computer's question)
    /// lies in the page beside the sidebar; its title and place are as wide as at the default width (read whole, no
    /// ellipsis); its actions sit under the two lines, inside the row; nothing overlaps, at rest or with the hover's X.
    #[gpui::test]
    fn needs_you_rows_fit_at_720(cx: &mut TestAppContext) {
        use super::super::Preset;
        cx.update(nova_kit::theme::init);
        let min = nova_kit::units::WINDOW_MIN_W;
        let b = |cx: &mut gpui::VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{sel} drawn"));
        for preset in [Preset::Waiting, Preset::DeviceQuestion] {
            let route = super::super::scene(preset);
            let (_v, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, Chrome::Mac));
            cx.run_until_parked();
            let s = cx.update(|_, cx| cx.global::<HomeState>().clone());
            assert!(s.waiting.len() >= 3, "rows to judge");
            let whole: Vec<(gpui::Pixels, gpui::Pixels)> = s.waiting.iter().map(|it| (b(cx, format!("wait-text-{}", it.id)).size.width, b(cx, format!("wait-place-{}", it.id)).size.width)).collect();
            cx.simulate_resize(gpui::size(gpui::px(min), gpui::px(900.)));
            cx.run_until_parked();
            for (it, (text_w, place_w)) in s.waiting.iter().zip(&whole) {
                let reject = it.actions.iter().find(|a| super::is_reject(&a.id));
                for hovered in [false, true] {
                    if hovered {
                        hover_past_fade(Box::leak(format!("wait-row-{}", it.id).into_boxed_str()), cx);
                    }
                    let row = b(cx, format!("wait-row-{}", it.id));
                    assert!(f32::from(row.left()) > nova_kit::units::SIDEBAR_W && f32::from(row.right()) <= min, "{}: the row is in the page: {row:?}", it.id);
                    let (text, place) = (b(cx, format!("wait-text-{}", it.id)), b(cx, format!("wait-place-{}", it.id)));
                    assert!(f32::from(text.size.width - *text_w).abs() < 0.5 && f32::from(place.size.width - *place_w).abs() < 0.5, "{} (hovered {hovered}): the title and place are whole: {text:?} was {text_w:?} wide, {place:?} was {place_w:?}", it.id);
                    let mut parts = vec![("title".to_string(), text), ("place".to_string(), place)];
                    for a in it.actions.iter().filter(|a| hovered || !super::is_reject(&a.id)) {
                        parts.push((a.id.to_string(), b(cx, format!("wait-{}-{}", it.id, a.id))));
                    }
                    assert!(parts.len() >= 3, "{}: an action is drawn", it.id);
                    for (i, (id, x)) in parts.iter().enumerate() {
                        assert!(x.size.width > gpui::px(0.) && x.left() >= row.left() && x.right() <= row.right() && x.top() >= row.top() && x.bottom() <= row.bottom(), "{} (hovered {hovered}): {id} lies inside its row: {x:?} in {row:?}", it.id);
                        for (other, y) in parts.iter().skip(i + 1) {
                            assert!(!x.intersects(y), "{} (hovered {hovered}): {id} and {other} overlap: {x:?} {y:?}", it.id);
                        }
                    }
                    for (id, ab) in parts.iter().skip(2) {
                        assert!(ab.top() >= place.bottom(), "{}: {id} sits under the two lines: {ab:?} {place:?}", it.id);
                    }
                    if reject.is_none() {
                        break;
                    }
                }
            }
            nova_kit::motion::set_virtual_now(None);
            cx.update(|w, _| w.remove_window());
        }
    }

    /// Ticket 529: the hovered-row shot's pointer sits on the "post" row (it carries a reject) at the scene's size.
    #[gpui::test]
    fn the_waiting_hover_scene_points_at_a_row_with_a_reject(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let scene = crate::pages::foundations::stages::find("i-home-waiting-hover").expect("the hover scene");
        let route = (scene.route)();
        let (_v, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(scene.width), gpui::px(scene.height)));
        cx.run_until_parked();
        let (x, y) = crate::pages::foundations::stages::hover(scene.id).expect("a named hover");
        let row = cx.debug_bounds("wait-row-post").expect("the post row");
        assert!(row.contains(&gpui::point(gpui::px(x), gpui::px(y))), "({x}, {y}) inside the post row: {row:?}");
    }

    /// Approve and reject: the primary shows at rest and the reject is the X its row's hover reveals
    /// beside the row, which still declines.
    #[gpui::test]
    fn a_reject_is_the_x_a_rows_hover_reveals(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::Waiting), Chrome::Mac));
        cx.run_until_parked();
        let approve = cx.debug_bounds("wait-post-approve").expect("the primary shows at rest");
        assert!(cx.debug_bounds("wait-post-decline").is_none(), "no x at rest");
        let row = cx.debug_bounds("wait-row-post").expect("the row");
        // The kit's clock, not the wall's: the X slides its last 8 px in over the hover fade, so where it sits depended
        // on how much real time the machine let pass (the flake under load). Pinned, then moved past the fade.
        let t0 = std::time::Instant::now();
        nova_kit::motion::set_virtual_now(Some(t0));
        cx.simulate_mouse_move(row.center(), None, Modifiers::none());
        cx.run_until_parked();
        nova_kit::motion::set_virtual_now(Some(t0 + nova_kit::motion::HOVER * 4));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        let x = cx.debug_bounds("wait-post-decline").expect("the hover reveals the x");
        let hovered = cx.debug_bounds("wait-post-approve").expect("the primary stays");
        // Ticket 529: the X opens to the left of the row's action, which keeps its place at the card's pad.
        assert!(x.right() <= hovered.left() && x.left() >= row.left(), "left of the row's action: {x:?} {hovered:?}");
        assert!((f32::from(hovered.right()) - f32::from(approve.right())).abs() <= 1.0, "the action does not move on hover: {approve:?} {hovered:?}");
        cx.simulate_click(x.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| cx.global::<HomeState>().asked[0].answer.clone()), "Declined");
        nova_kit::motion::set_virtual_now(None);
    }

    /// The sample's linked-computer question row.
    fn device() -> String {
        super::super::device_question_row().id.to_string()
    }

    fn device_scene(cx: &mut TestAppContext) -> (gpui::Entity<crate::Nova>, &mut gpui::VisualTestContext) {
        cx.update(nova_kit::theme::init);
        let scene = crate::registry::find("home-device-question").expect("the scene");
        let route = (scene.route)();
        let (v, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(scene.width), gpui::px(scene.height)));
        cx.run_until_parked();
        (v, cx)
    }

    fn at(cx: &mut gpui::VisualTestContext, what: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
        cx.debug_bounds(Box::leak(what.to_string().into_boxed_str()))
    }

    /// 636: the linked computer's question is the first Needs you row, drawn with the row's own parts: 64 tall, one
    /// title line that ends left of Allow (a 200 character one too), Allow at the next row's primary edge, Deny only as
    /// the hover's X. Sample mode answers nothing: a click on Allow keeps the row.
    #[gpui::test]
    fn the_device_question_row_keeps_the_rows_bounds(cx: &mut TestAppContext) {
        let device = device();
        let (nova, cx) = device_scene(cx);
        let s = cx.update(|_, cx| cx.global::<HomeState>().clone());
        assert_eq!(s.waiting.first().map(|w| w.id.to_string()).as_deref(), Some(device.as_str()), "first");
        assert_eq!(s.waiting.len(), 3, "the head pill and the tab count are this length");
        // Contract change (docs/sidebar-clean-plan.md slice 1): Home holds Needs you, so the count is on Home's row.
        let home = nova.read_with(cx, |n, _| n.model.nav.iter().find(|i| i.route == Route::Home).and_then(|i| i.meta.clone()).map(|m| m.to_string()));
        assert_eq!(home, Some(s.waiting.len().to_string()), "the sidebar's Home count is the Needs you count");
        assert!(at(cx, "home-waiting-count").is_some());
        let row = at(cx, &format!("wait-row-{device}")).expect("the row");
        assert!((f32::from(row.size.height) - f32::from(nova_kit::units::u(64.))).abs() <= 1.0, "64 tall: {row:?}");
        let allow = at(cx, &format!("wait-{device}-allow")).expect("Allow at rest");
        let next = &s.waiting[1];
        let primary = next.actions.iter().find(|a| a.primary).expect("the next row's primary");
        let other = at(cx, &format!("wait-{}-{}", next.id, primary.id)).expect("drawn");
        assert!((f32::from(allow.right()) - f32::from(other.right())).abs() <= 1.0, "one edge: {allow:?} {other:?}");
        assert!(at(cx, &format!("wait-{device}-deny")).is_none(), "no X at rest");
        // Contract change: one line of the title's 14 body, whose line is the kit's (Reason's 20).
        let line = nova_kit::units::u(nova_kit::typeface::line_of(nova_kit::typeface::Role::BODY)) + nova_kit::units::u(2. * nova_kit::typeface::INK_OVERHANG) + nova_kit::units::u(4.);
        let one_line = |cx: &mut gpui::VisualTestContext, allow: gpui::Bounds<gpui::Pixels>| {
            let title = at(cx, &format!("wait-title-{device}")).expect("the title");
            assert!(title.size.height <= line, "one line: {title:?}");
            assert!(title.top() >= row.top() && title.bottom() <= row.bottom(), "inside the row: {title:?} {row:?}");
            assert!(title.right() <= allow.left(), "ends left of Allow: {title:?} {allow:?}");
        };
        one_line(cx, allow);

        hover_past_fade(Box::leak(format!("wait-row-{device}").into_boxed_str()), cx);
        let x = at(cx, &format!("wait-{device}-deny")).expect("the hover reveals Deny's X");
        let hovered = at(cx, &format!("wait-{device}-allow")).expect("Allow stays");
        assert!(x.right() <= hovered.left(), "left of Allow: {x:?} {hovered:?}");
        assert!((f32::from(hovered.right()) - f32::from(allow.right())).abs() <= 1.0, "Allow does not move: {allow:?} {hovered:?}");
        nova_kit::motion::set_virtual_now(None);

        cx.update(|w, cx| super::update(w, cx, |s| s.waiting[0].title = "w".repeat(200).into()));
        cx.run_until_parked();
        one_line(cx, allow);

        cx.simulate_click(allow.center(), Modifiers::none());
        cx.run_until_parked();
        let after = cx.update(|_, cx| cx.global::<HomeState>().clone());
        assert_eq!(after.waiting.first().map(|w| w.id.to_string()).as_deref(), Some(device.as_str()), "sample mode answers nothing");
        assert_eq!(after.asked.len(), s.asked.len());
    }

    /// Review N1: a row's (or the sheet's) clock restarts when it is drawn somewhere new, drawn again after a frame that
    /// did not draw it, or the window comes to the front; drawn again where it was, it runs on; behind, it holds.
    #[test]
    fn a_rows_clock_restarts_when_it_moves_returns_or_the_window_comes_forward() {
        let id: gpui::SharedString = "device:c2:r1:ap1".into();
        let at = |y: f32| gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(y)), gpui::size(gpui::px(600.), gpui::px(64.)));
        let tick = || std::thread::sleep(std::time::Duration::from_millis(2));
        let mut p = super::Placed::default();
        p.frame(true, |_| true);
        assert_eq!(p.since(&id), None, "never drawn");
        p.saw(&id, at(0.), 1.);
        let first = p.since(&id).expect("drawn");
        tick();
        p.frame(true, |_| true);
        p.saw(&id, at(0.), 1.);
        assert_eq!(p.since(&id), Some(first), "drawn again where it was: its clock runs on");
        tick();
        p.saw(&id, at(64.), 1.);
        let moved = p.since(&id).expect("drawn");
        assert!(moved > first, "moved: it starts again");
        tick();
        p.frame(true, |x| *x != id);
        assert_eq!(p.since(&id), None, "a frame that does not draw it forgets it");
        p.saw(&id, at(64.), 1.);
        assert!(p.since(&id).expect("drawn") > moved, "drawn again: it starts again");
        // Expectations changed by review32 F1: behind, nothing is settled (the frame saw the window behind), and the
        // window coming to the front forgets every row when GPUI says so (`front`), not at the next frame it draws.
        p.frame(false, |_| true);
        assert_eq!(p.rect(&id), Some(at(64.)), "the window going to the back keeps where it is");
        assert_eq!(p.since(&id), None, "but while the last frame saw the window behind, nothing is settled");
        p.front();
        p.frame(true, |_| true);
        assert_eq!(p.since(&id), None, "the window coming to the front forgets every row");
        p.saw(&id, at(64.), 1.);
        assert!(p.since(&id).is_some(), "drawn in front again, its clock starts");
    }

    /// Review N1 and N7 (mutants M7, M8): a linked computer's Allow acts only on a settled mouse click, 500 ms after its
    /// row or sheet was drawn where it is; never the window's first click, a double click's second, a touch or a key.
    /// A refusal says why (a double click's second silently). A No and the store's items are not held.
    #[gpui::test]
    fn a_device_allow_takes_only_a_settled_mouse_click(cx: &mut TestAppContext) {
        use gpui::{ClickEvent, MouseButton, MouseClickEvent, MouseDownEvent, MouseUpEvent, TouchClickEvent};
        use std::time::{Duration, Instant};
        let mouse = |first: bool, n: usize| {
            let position = gpui::point(gpui::px(10.), gpui::px(10.));
            ClickEvent::Mouse(MouseClickEvent {
                down: MouseDownEvent { button: MouseButton::Left, position, modifiers: Modifiers::none(), click_count: n, first_mouse: first },
                up: MouseUpEvent { button: MouseButton::Left, position, modifiers: Modifiers::none(), click_count: n },
            })
        };
        let touch = ClickEvent::Touch(TouchClickEvent { position: gpui::point(gpui::px(10.), gpui::px(10.)), tap_count: 1, long_press: false });
        let key = ClickEvent::default();
        assert!(key.is_keyboard());
        let ago = |ms: u64| Some(Instant::now() - Duration::from_millis(ms));
        assert_eq!(super::super::real::FRESH_MS, 500);
        let item = "device:c2:r1:ap1:0:ab";
        let said = |cx: &mut TestAppContext| cx.update(|cx| nova_kit::overlays::layer(cx).read(cx).toast_texts());
        // `pressed`: its press went down on it settled, in a window GPUI had in front, which is in front still.
        for (what, e, placed, pressed, acts, why) in [
            ("a settled click", mouse(false, 1), ago(550), true, true, None),
            ("450 ms after it was drawn there", mouse(false, 1), ago(450), true, false, Some(super::JUST_SHOWN)),
            ("never drawn", mouse(false, 1), None, true, false, Some(super::JUST_SHOWN)),
            ("its press found it unsettled or the window behind (review40)", mouse(false, 1), ago(5_000), false, false, Some(super::JUST_SHOWN)),
            ("the click that brings the window forward", mouse(true, 1), ago(5_000), true, false, Some(super::JUST_SHOWN)),
            ("a double click's second", mouse(false, 2), ago(5_000), true, false, None),
            ("a touch", touch, ago(5_000), true, false, Some(super::CLICK_ALLOW)),
            ("a key", key.clone(), ago(5_000), true, false, Some(super::CLICK_ALLOW)),
        ] {
            let before = said(cx);
            assert_eq!(cx.update(|cx| super::acts(item, "allow", &e, placed, pressed, None, cx)), acts, "{what}");
            let after = said(cx);
            match why {
                Some(w) => assert_eq!(after.last().map(|t| t.as_ref()), Some(w), "{what} says why"),
                None => assert_eq!(after, before, "{what}: no toast"),
            }
        }
        assert!(cx.update(|cx| super::acts(item, "deny", &key, None, false, None, cx)), "a No is never held");
        assert!(cx.update(|cx| super::acts("approval:ap1", "allow", &key, None, false, None, cx)), "the store's items are its own");
    }

    /// Review40: a click is judged by what its press found as it went down: the row settled where it is, in a window
    /// GPUI had in front. A press from behind, or on a row not yet settled, says No to its click however long it is
    /// held; so does a press made before the window last came to the front, on another row, a click it is not, or one let
    /// go with the window behind.
    #[test]
    fn a_click_is_judged_by_what_its_press_found() {
        use gpui::{ClickEvent, MouseButton, MouseClickEvent, MouseDownEvent, MouseUpEvent};
        use std::time::{Duration, Instant};
        let id: gpui::SharedString = "device:c2:r1:ap1".into();
        let row = gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), gpui::size(gpui::px(600.), gpui::px(64.)));
        let here = gpui::point(gpui::px(10.), gpui::px(10.));
        let click = |position: gpui::Point<gpui::Pixels>| {
            ClickEvent::Mouse(MouseClickEvent {
                down: MouseDownEvent { button: MouseButton::Left, position, modifiers: Modifiers::none(), click_count: 1, first_mouse: false },
                up: MouseUpEvent { button: MouseButton::Left, position, modifiers: Modifiers::none(), click_count: 1 },
            })
        };
        let t0 = Instant::now();
        let at = |ms: u64| nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
        at(0);
        let mut p = super::Placed::default();
        p.frame(true, |_| true);
        p.saw(&id, row, 1.);
        at(600);
        assert!(!p.pressed(&id, &click(here), true), "no press yet");
        p.down(&id, here, false);
        assert!(!p.pressed(&id, &click(here), true), "GPUI had the window behind as it went down");
        p.down(&id, here, true);
        assert!(p.pressed(&id, &click(here), true), "settled, in front: its click may say Yes");
        assert!(!p.pressed(&id, &click(here), false), "but not let go with the window behind");
        assert!(!p.pressed("device:c2:r1:ap2", &click(here), true), "not on another row");
        assert!(!p.pressed(&id, &click(gpui::point(gpui::px(11.), gpui::px(10.))), true), "nor for another press");
        assert!(!p.pressed(&id, &ClickEvent::default(), true), "a key has no press");
        p.front();
        assert!(!p.pressed(&id, &click(here), true), "the window came to the front since it went down");
        p.frame(true, |_| true);
        p.saw(&id, row, 1.);
        p.down(&id, here, true);
        assert!(!p.pressed(&id, &click(here), true), "drawn in front again a moment ago: not settled as it went down");
        at(1_200);
        assert!(!p.pressed(&id, &click(here), true), "settling while the button is held counts for nothing");
        p.frame(false, |_| true);
        p.down(&id, here, true);
        assert!(!p.pressed(&id, &click(here), true), "the last frame drawn saw the window behind");
        nova_kit::motion::set_virtual_now(None);
    }

    /// A row's probe alone, 600 by 64 at the window's corner; with `cover` something over its left half that takes the
    /// pointer, with `clip` a parent that shows only its top half. `Placed::default` has no activation observer and no
    /// per-frame check (849).
    struct Lone {
        placed: gpui::Entity<super::Placed>,
        id: gpui::SharedString,
        cover: bool,
        clip: bool,
    }

    impl gpui::Render for Lone {
        fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            use gpui::{div, px, InteractiveElement, ParentElement, Styled};
            let row = div().absolute().w(px(600.)).h(px(64.)).child(super::probe(&self.placed, &self.id));
            let row = if self.clip { div().absolute().w(px(600.)).h(px(32.)).overflow_hidden().child(row) } else { row };
            div().size_full().relative().child(row).children(self.cover.then(|| div().absolute().w(px(300.)).h(px(64.)).occlude()))
        }
    }

    fn lone(cx: &mut TestAppContext) -> (gpui::Entity<super::Placed>, gpui::SharedString, gpui::Entity<Lone>, &mut gpui::VisualTestContext) {
        cx.update(nova_kit::theme::init);
        let id: gpui::SharedString = "device:c2:r1:ap1".into();
        let (view, vcx) = cx.add_window_view(|_, cx| Lone { placed: gpui::AppContext::new(cx, |_| super::Placed::default()), id: "device:c2:r1:ap1".into(), cover: false, clip: false });
        let placed = view.read_with(vcx, |l, _| l.placed.clone());
        (placed, id, view, vcx)
    }

    fn one_frame(vcx: &mut gpui::VisualTestContext) {
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }

    fn left_press(at: gpui::Point<gpui::Pixels>) -> gpui::MouseDownEvent {
        gpui::MouseDownEvent { button: gpui::MouseButton::Left, position: at, modifiers: Modifiers::none(), click_count: 1, first_mouse: false }
    }

    fn left_click(at: gpui::Point<gpui::Pixels>) -> gpui::ClickEvent {
        let up = gpui::MouseUpEvent { button: gpui::MouseButton::Left, position: at, modifiers: Modifiers::none(), click_count: 1 };
        gpui::ClickEvent::Mouse(gpui::MouseClickEvent { down: left_press(at), up })
    }

    /// Mutant ME: the press handler asks GPUI itself whether the window is in front. The row's
    /// last frame saw the window in front and it is settled, but GPUI has the test window behind and nothing else
    /// (no activation observer) can refuse it: only the handler's own check says No. In front, the same press counts.
    #[gpui::test]
    fn the_press_handler_asks_gpui_whether_the_window_is_in_front(cx: &mut TestAppContext) {
        use std::time::{Duration, Instant};
        let (placed, id, _view, vcx) = lone(cx);
        let t0 = Instant::now();
        nova_kit::motion::set_virtual_now(Some(t0));
        one_frame(vcx);
        placed.update(vcx, |p, _| p.frame(true, |_| true));
        nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(600)));
        let here = gpui::point(gpui::px(450.), gpui::px(10.));
        let press = |vcx: &mut gpui::VisualTestContext| vcx.update(|w, cx| super::on_press(&placed, &id)(&left_press(here), w, cx));
        assert!(!vcx.update(|w, _| w.is_window_active()), "GPUI has the test window behind");
        press(vcx);
        assert!(!placed.read_with(vcx, |p, _| p.pressed(&id, &left_click(here), true)), "a press GPUI had behind is no Yes");
        vcx.update(|w, _| w.activate_window());
        vcx.run_until_parked();
        assert!(vcx.update(|w, _| w.is_window_active()), "in front");
        press(vcx);
        assert!(placed.read_with(vcx, |p, _| p.pressed(&id, &left_click(here), true)), "in front, settled, uncovered: it counts");
        nova_kit::motion::set_virtual_now(None);
    }

    /// 849: a press, and the release of a press, see what the last frame drew over the row. One frame with something
    /// that takes the pointer over the row's left half: a press on its right half is not settled, and a press made
    /// settled is no Yes at its release; the row's clock starts again then. With nothing over it, it counts.
    #[gpui::test]
    fn a_press_and_its_release_see_what_the_last_frame_drew_over_the_row(cx: &mut TestAppContext) {
        use std::time::{Duration, Instant};
        let (placed, id, view, vcx) = lone(cx);
        vcx.update(|w, _| w.activate_window());
        vcx.run_until_parked();
        let t0 = Instant::now();
        let at = |ms: u64| nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
        at(0);
        one_frame(vcx);
        placed.update(vcx, |p, _| p.frame(true, |_| true));
        let cover = |vcx: &mut gpui::VisualTestContext, on: bool| {
            view.update(vcx, |l, cx| {
                l.cover = on;
                cx.notify();
            });
            one_frame(vcx);
        };
        let here = gpui::point(gpui::px(450.), gpui::px(10.));
        let press = |vcx: &mut gpui::VisualTestContext| vcx.update(|w, cx| super::on_press(&placed, &id)(&left_press(here), w, cx));
        let pressed = |vcx: &mut gpui::VisualTestContext| placed.read_with(vcx, |p, _| p.pressed(&id, &left_click(here), true));
        at(600);
        cover(vcx, true);
        press(vcx);
        assert!(!pressed(vcx), "the last frame drew something over the row: its press is not settled");
        cover(vcx, false);
        at(1_200);
        one_frame(vcx);
        press(vcx);
        assert!(pressed(vcx), "uncovered since 600 ms ago: it counts");
        cover(vcx, true);
        let (since, ok, _) = vcx.update(|w, cx| super::judged(&placed, &id, &left_click(here), w, cx));
        assert!(ok && !super::settled_since(since), "covered after the press, before its release: no Yes ({since:?})");
        nova_kit::motion::set_virtual_now(None);
    }

    /// 849, fail closed: a row its parent cuts off (half scrolled out of view) is never settled, however long it is
    /// drawn there; shown whole, it settles as before.
    #[gpui::test]
    fn a_row_its_parent_cuts_off_is_never_settled(cx: &mut TestAppContext) {
        use std::time::{Duration, Instant};
        let (placed, id, view, vcx) = lone(cx);
        vcx.update(|w, _| w.activate_window());
        vcx.run_until_parked();
        let t0 = Instant::now();
        let at = |ms: u64| nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
        at(0);
        view.update(vcx, |l, cx| {
            l.clip = true;
            cx.notify();
        });
        one_frame(vcx);
        placed.update(vcx, |p, _| p.frame(true, |_| true));
        let here = gpui::point(gpui::px(450.), gpui::px(10.));
        let press = |vcx: &mut gpui::VisualTestContext| vcx.update(|w, cx| super::on_press(&placed, &id)(&left_press(here), w, cx));
        let pressed = |vcx: &mut gpui::VisualTestContext| placed.read_with(vcx, |p, _| p.pressed(&id, &left_click(here), true));
        at(5_000);
        one_frame(vcx);
        press(vcx);
        assert!(!pressed(vcx), "drawn 5 s but cut in half: not settled");
        view.update(vcx, |l, cx| {
            l.clip = false;
            cx.notify();
        });
        one_frame(vcx);
        at(5_600);
        press(vcx);
        assert!(pressed(vcx), "whole for 600 ms: it counts");
        nova_kit::motion::set_virtual_now(None);
    }

    /// Drawn frames: the sheet takes focus as it draws, so the keys below reach it (Escape proves they do).
    fn frames(cx: &mut gpui::VisualTestContext) {
        for _ in 0..3 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
    }

    /// A real key: down, then up (GPUI clicks a focused element on the key's release; a key-down alone never does).
    fn key(cx: &mut gpui::VisualTestContext, k: &'static str) {
        cx.simulate_keystrokes(k);
        let keystroke = gpui::Keystroke::parse(k).unwrap();
        cx.update(|w, cx| {
            w.dispatch_event(gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }), cx);
        });
        frames(cx);
    }

    /// 636: a click on the row opens its detail sheet with Allow, Deny and Close and the question once, whole (review
    /// nit: it was the title and again the body). Tab to Allow, then Space, and Enter answer nothing and keep it open
    /// (review F1; `tests_real` proves no answer leaves); Escape closes it.
    #[gpui::test]
    fn the_detail_sheet_shows_allow_and_deny_and_keys_answer_nothing(cx: &mut TestAppContext) {
        let device = device();
        let (_nova, cx) = device_scene(cx);
        let long = "Use notepad.exe on Home PC to type the launch notes into the open document and save it there? ".repeat(2);
        cx.update(|w, cx| super::update(w, cx, |s| s.waiting[0].title = long.trim().to_string().into()));
        cx.run_until_parked();
        let row = at(cx, &format!("wait-row-{device}")).expect("the row");
        cx.simulate_click(gpui::point(row.left() + nova_kit::units::u(300.), row.center().y), Modifiers::none());
        frames(cx);
        let open = |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| nova_kit::overlays::is_open(super::DETAIL, cx));
        assert!(open(cx), "the row's click opens its detail");
        for id in ["wait-detail-allow", "wait-detail-deny", "wait-detail-close"] {
            assert!(at(cx, id).is_some(), "{id} in the sheet");
        }
        assert!(at(cx, "wait-detail-body").is_none(), "the question is not printed twice");
        let title = at(cx, "wait-detail-title").expect("the question in the sheet's head");
        assert!(title.size.height > nova_kit::units::u(30.), "whole, on more lines than one: {title:?}");
        let before = cx.update(|_, cx| cx.global::<HomeState>().clone());
        key(cx, "tab");
        key(cx, "space");
        assert!(open(cx), "Space on Allow presses nothing in the sheet");
        key(cx, "enter");
        assert!(open(cx), "nor Enter");
        assert_eq!(cx.update(|_, cx| cx.global::<HomeState>().clone()), before);
        key(cx, "escape");
        assert!(!open(cx), "Escape closes it");
        assert_eq!(cx.update(|_, cx| cx.global::<HomeState>().clone()), before);
    }
    /// Home's Needs you leads with a friend's workspace invite: its ask, the notice its Join is the yes to (said before
    /// the yes, as People says it) and the friend's name once. Join is held as a linked computer's Allow is: a click on
    /// a card just come into view, or Y, joins nothing and says why; a settled click joins, and the next card comes up.
    #[gpui::test]
    fn a_workspace_invite_is_joined_from_home_in_one_settled_press(cx: &mut TestAppContext) {
        use std::time::{Duration, Instant};
        cx.update(nova_kit::theme::init);
        let t0 = Instant::now();
        let at = |ms: u64| nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
        at(0);
        let route = super::super::scene(super::super::Preset::WorkspaceInvite);
        let (_v, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route, Chrome::Mac));
        vcx.update(|w, _| w.activate_window());
        let frames = |vcx: &mut gpui::VisualTestContext| {
            for _ in 0..3 {
                vcx.run_until_parked();
                vcx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                });
            }
        };
        frames(vcx);
        let ask = nova_data::seq_shell::peers::ws_invites::ws_sentence("pending", "Ana Ruiz", "Studio", "member");
        let words = vcx.update(|w, cx| {
            w.refresh();
            let ((), words) = nova_kit::typeface::words_in(|| w.draw(cx).clear(cx));
            words.into_iter().map(|s| s.to_string()).collect::<Vec<_>>()
        });
        for line in [ask.as_str(), nova_data::seq_shell::peers::ws_invites::WS_SHARED_NOTICE] {
            assert!(words.iter().any(|w| w == line), "{line:?} in {words:?}");
        }
        assert!(!words.iter().any(|w| w == "Ana Ruiz"), "the name is in the ask, not a line of its own: {words:?}");
        let toasts = |vcx: &mut gpui::VisualTestContext| vcx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts().iter().map(|t| t.to_string()).collect::<Vec<_>>());
        let waiting = |vcx: &mut gpui::VisualTestContext| vcx.update(|_, cx| cx.global::<HomeState>().waiting.iter().any(|w| w.id.as_ref() == "ws:w1"));
        let join = vcx.debug_bounds("deck-join").expect("Join on Home");
        vcx.simulate_click(join.center(), Modifiers::none());
        frames(vcx);
        assert!(waiting(vcx) && toasts(vcx).last().map(String::as_str) == Some(super::JOIN_JUST_SHOWN), "just shown: held, {:?}", toasts(vcx));
        at(700);
        frames(vcx);
        vcx.simulate_keystrokes("y");
        frames(vcx);
        assert!(waiting(vcx) && toasts(vcx).last().map(String::as_str) == Some(super::CLICK_JOIN), "Y joins nothing: {:?}", toasts(vcx));
        let join = vcx.debug_bounds("deck-join").expect("Join on Home");
        vcx.simulate_click(join.center(), Modifiers::none());
        frames(vcx);
        nova_kit::motion::set_virtual_now(None);
        let s = vcx.update(|_, cx| cx.global::<HomeState>().clone());
        assert!(!waiting(vcx), "a settled click joins");
        assert_eq!(s.asked.first().map(|a| a.answer.as_str()), Some("Joined"));
    }

    /// An invite's Join takes a settled mouse click only (as `a_device_allow_takes_only_a_settled_mouse_click`), in
    /// the invite's own words; its Decline is never held.
    #[gpui::test]
    fn an_invite_join_takes_only_a_settled_mouse_click(cx: &mut TestAppContext) {
        use gpui::{ClickEvent, MouseButton, MouseClickEvent, MouseDownEvent, MouseUpEvent};
        use std::time::{Duration, Instant};
        let position = gpui::point(gpui::px(10.), gpui::px(10.));
        let mouse = ClickEvent::Mouse(MouseClickEvent {
            down: MouseDownEvent { button: MouseButton::Left, position, modifiers: Modifiers::none(), click_count: 1, first_mouse: false },
            up: MouseUpEvent { button: MouseButton::Left, position, modifiers: Modifiers::none(), click_count: 1 },
        });
        let key = ClickEvent::default();
        let ago = |ms: u64| Some(Instant::now() - Duration::from_millis(ms));
        let said = |cx: &mut TestAppContext| cx.update(|cx| nova_kit::overlays::layer(cx).read(cx).toast_texts());
        assert!(cx.update(|cx| super::acts("ws:w1", "join", &mouse, ago(550), true, None, cx)), "a settled click joins");
        assert!(!cx.update(|cx| super::acts("ws:w1", "join", &mouse, ago(450), true, None, cx)));
        assert_eq!(said(cx).last().map(|t| t.to_string()).as_deref(), Some(super::JOIN_JUST_SHOWN));
        assert!(!cx.update(|cx| super::acts("ws:w1", "join", &key, ago(5_000), true, None, cx)));
        assert_eq!(said(cx).last().map(|t| t.to_string()).as_deref(), Some(super::CLICK_JOIN));
        assert!(cx.update(|cx| super::acts("ws:w1", "decline", &key, None, false, None, cx)), "a Decline is never held");
    }
}

/// 849 round 2: what `Hitbox::is_covered` reads in the last frame, on a row's probe at (100, 100), 600 by 64, with
/// something drawn after it. The `atk_` tests are the security review's (PR 861), adopted as they were written.
#[cfg(test)]
mod cover {
    use gpui::{div, point, px, size, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, SharedString, Styled, TestAppContext, VisualTestContext, Window};

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Over {
        None,
        /// Something that takes the pointer but lets scrolls through, over part of the row.
        ExceptScroll,
        /// An occluder over the row's middle whose parent clips it wholly away.
        Clipped,
        /// An occluder over the row's right end whose parent shows only the part beside the row.
        ClippedBeside,
        /// The row's parent shows only its lower half.
        CutTop,
        /// The row is not drawn.
        Gone,
        /// The row fills a card whose border (this wide) clips, as Home's cards do.
        Card(f32),
        /// The row's parent is one device pixel narrower than the row.
        OneDevicePixel,
    }

    struct Scene {
        placed: Entity<super::Placed>,
        id: SharedString,
        over: Over,
    }

    impl Render for Scene {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let probe = super::probe(&self.placed, &self.id);
            let b = |x: f32, y: f32, w: f32, h: f32| div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h));
            let root = div().size_full().relative();
            let row = match self.over {
                Over::Gone => return root,
                Over::CutTop => b(100., 132., 600., 32.).overflow_hidden().child(div().absolute().top(px(-32.)).w(px(600.)).h(px(64.)).child(probe)),
                Over::Card(border) => b(100., 100., 600., 64.).border(px(border)).border_color(gpui::black()).overflow_hidden().child(div().size_full().child(probe)),
                Over::OneDevicePixel => b(100., 100., 600. - 1. / window.scale_factor(), 64.).overflow_hidden().child(div().w(px(600.)).h(px(64.)).child(probe)),
                _ => b(100., 100., 600., 64.).child(probe),
            };
            let root = root.child(row);
            match self.over {
                Over::ExceptScroll => root.child(b(300., 110., 50., 20.).block_mouse_except_scroll()),
                Over::Clipped => root.child(b(200., 100., 100., 64.).overflow_hidden().child(div().absolute().left(px(200.)).top_0().w(px(100.)).h(px(64.)).occlude())),
                Over::ClippedBeside => root.child(b(720., 100., 200., 64.).overflow_hidden().child(div().absolute().left(px(-120.)).top_0().w(px(300.)).h(px(64.)).occlude())),
                _ => root,
            }
        }
    }

    fn one_frame(vcx: &mut VisualTestContext) {
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }

    /// The scene at `scale`, drawn with `first` and then with `then`: whether the probe's hitbox from the first frame
    /// counts as covered in the last, and whether GPUI's own hit test reaches it at `p`.
    fn verdict(cx: &mut TestAppContext, scale: f32, first: Over, then: Over, p: (f32, f32)) -> (bool, bool) {
        cx.update(nova_kit::theme::init);
        let id: SharedString = "device:x".into();
        let (view, vcx) = cx.add_window_view(|_, cx| Scene { placed: gpui::AppContext::new(cx, |_| super::Placed::default()), id: "device:x".into(), over: first });
        vcx.simulate_scale_factor_change(scale);
        vcx.simulate_resize(size(px(1000.), px(600.)));
        one_frame(vcx);
        view.update(vcx, |s, cx| {
            s.over = then;
            cx.notify();
        });
        one_frame(vcx);
        // The hitbox the probe last inserted: this frame's, or the first frame's when this one did not draw the row.
        let placed = view.read_with(vcx, |s, _| s.placed.clone());
        let hit = placed.read_with(vcx, |p, _| p.hit.get(&id).cloned()).expect("the probe drew its hitbox");
        let v = vcx.update(|w, _| (hit.is_covered(w), hit.is_hovered_at(point(px(p.0), px(p.1)), w)));
        vcx.update(|w, _| w.remove_window());
        v
    }

    fn covered(cx: &mut TestAppContext, over: Over, p: (f32, f32)) -> (bool, bool) {
        verdict(cx, 1., over, over, p)
    }

    #[gpui::test]
    fn atk_block_except_scroll_counts(cx: &mut TestAppContext) {
        assert!(covered(cx, Over::ExceptScroll, (400., 130.)).0);
    }

    /// An occluder its parent clips away entirely: GPUI's hit test reaches the row there; is_covered agrees.
    #[gpui::test]
    fn atk_wholly_clipped_occluder(cx: &mut TestAppContext) {
        let (c, hovered) = covered(cx, Over::Clipped, (400., 130.));
        assert!(hovered, "GPUI's hit test sees nothing over the row");
        assert!(!c, "nothing drawn over the row, yet is_covered says covered");
    }

    #[gpui::test]
    fn atk_cut_at_the_top(cx: &mut TestAppContext) {
        assert!(covered(cx, Over::CutTop, (400., 150.)).0);
    }

    /// Mutant R4: an occluder counts only where its own parent lets it show. Its bounds run over the row's right end,
    /// but its parent shows only the part beside the row: GPUI's hit test reaches the row there, and it is not covered.
    #[gpui::test]
    fn an_occluder_counts_only_where_its_own_clip_shows_it(cx: &mut TestAppContext) {
        let (c, hovered) = covered(cx, Over::ClippedBeside, (650., 130.));
        assert!(hovered, "GPUI's hit test reaches the row under the occluder's clipped-off part");
        assert!(!c, "the occluder shows only beside the row");
    }

    /// Mutant R2, fail closed: a row the last frame did not draw counts as covered.
    #[gpui::test]
    fn a_row_the_last_frame_did_not_draw_counts_as_covered(cx: &mut TestAppContext) {
        assert!(!verdict(cx, 1., Over::None, Over::None, (400., 130.)).0, "drawn, nothing over it");
        assert!(verdict(cx, 1., Over::None, Over::Gone, (400., 130.)).0, "not drawn in the last frame");
    }

    /// Review L5: a row a frame no longer draws is forgotten with its hitbox.
    #[gpui::test]
    fn a_forgotten_row_leaves_its_hitbox_too(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (view, vcx) = cx.add_window_view(|_, cx| Scene { placed: gpui::AppContext::new(cx, |_| super::Placed::default()), id: "device:x".into(), over: Over::None });
        one_frame(vcx);
        let placed = view.read_with(vcx, |s, _| s.placed.clone());
        assert_eq!(placed.read_with(vcx, |p, _| p.hit.len()), 1, "drawn: its hitbox is kept");
        placed.update(vcx, |p, _| p.frame(true, |_| false));
        assert_eq!(placed.read_with(vcx, |p, _| (p.at.len(), p.hit.len())), (0, 0), "forgotten, hitbox and all");
    }

    /// Review H1: a row that fills a card whose border clips is whole at every scale factor, however the border's
    /// width rounds to device pixels; a parent one device pixel narrower than the row cuts it at every scale.
    #[gpui::test]
    fn a_row_is_cut_only_where_a_device_pixel_is_clipped(cx: &mut TestAppContext) {
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.5, 3.] {
            for border in [0.5, 1. / scale, 1.] {
                assert!(!verdict(cx, scale, Over::Card(border), Over::Card(border), (400., 130.)).0, "{scale}x, a {border} px border: whole");
            }
            assert!(verdict(cx, scale, Over::OneDevicePixel, Over::OneDevicePixel, (400., 130.)).0, "{scale}x: one device pixel clipped is a cut");
        }
    }
}

/// 849 round 2 (review H1, M2): on the real Home device scene at each scale factor and window width, the question row
/// fits the page, an Allow something covered a moment ago is refused, and a settled, uncovered one answers. Each
/// setting runs in a process of its own (the test binary again, on [`one_setting`]): the overlay layer, the kit's
/// scale and the per-frame checks are one per process, and carried state from one window to the next (review).
#[cfg(test)]
mod scales {
    use gpui::{px, size, IntoElement, Modifiers, Styled, TestAppContext, VisualTestContext};
    use std::time::{Duration, Instant};

    const SCALES: [f32; 7] = [1., 1.25, 1.5, 1.75, 2., 2.5, 3.];
    const WIDTHS: [f32; 6] = [760., 1000., 1140., 1213.92, 1441.21, 1600.];
    const ENV: &str = "NOVA_849_SETTING";

    fn frames(vcx: &mut VisualTestContext) {
        for _ in 0..3 {
            vcx.run_until_parked();
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
        }
        vcx.run_until_parked();
    }

    fn toasts(vcx: &mut VisualTestContext) -> Vec<String> {
        vcx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts().iter().map(|t| t.to_string()).collect())
    }

    /// One setting, `NOVA_849_SETTING` = "scale width"; without it, nothing. Prints the setting's line for the sweep.
    #[gpui::test]
    fn one_setting(cx: &mut TestAppContext) {
        let Some((scale, width)) = std::env::var(ENV).ok().and_then(|v| {
            let mut it = v.split(' ').map(|x| x.parse::<f32>().ok());
            Some((it.next()??, it.next()??))
        }) else {
            return;
        };
        cx.update(nova_kit::theme::init);
        let device = super::super::device_question_row().id.to_string();
        let (row_sel, title_sel, allow_sel) = (format!("wait-row-{device}"), format!("wait-title-{device}"), format!("wait-{device}-allow"));
        let bounds = |vcx: &mut VisualTestContext, s: &str| vcx.debug_bounds(Box::leak(s.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{s} is drawn"));
        let route = super::super::scene(super::super::Preset::DeviceQuestion);
        let t0 = Instant::now();
        let at = |ms: u64| nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
        at(0);
        let (_v, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        vcx.simulate_scale_factor_change(scale);
        vcx.simulate_resize(size(px(width), px(900.)));
        vcx.update(|w, _| w.activate_window());
        frames(vcx);
        let row = bounds(vcx, &row_sel);
        let fits = row.right() <= px(width);
        at(700);
        frames(vcx);
        // Covered: a menu hung under the title (its click-away catcher covers every row) for a while, then closed.
        let title = bounds(vcx, &title_sel);
        vcx.update(|w, cx| {
            let anchor = nova_kit::overlays::to_layer(title, cx);
            let place = nova_kit::overlays::Placement::new(nova_kit::overlays::Side::Bottom, nova_kit::overlays::Align::Start);
            let menu = nova_kit::overlays::Overlay::popover("menu-849", anchor, place, |_, _| gpui::div().w(nova_kit::u(200.)).h(nova_kit::u(120.)).into_any_element());
            nova_kit::overlays::open(menu, w, cx);
        });
        frames(vcx);
        at(1_400);
        frames(vcx);
        vcx.update(nova_kit::overlays::close);
        frames(vcx);
        at(1_500);
        frames(vcx);
        at(1_600);
        frames(vcx);
        let allow = bounds(vcx, &allow_sel);
        let n = toasts(vcx).len();
        vcx.simulate_click(allow.center(), Modifiers::none());
        vcx.run_until_parked();
        let said = toasts(vcx);
        let refused = said.len() == n + 1 && said.last().map(String::as_str) == Some(super::JUST_SHOWN);
        // Settled and uncovered since: the same click goes through the guard (the sample answers nothing more).
        at(2_200);
        frames(vcx);
        let n = toasts(vcx).len();
        let again = bounds(vcx, &allow_sel).center();
        vcx.simulate_click(again, Modifiers::none());
        vcx.run_until_parked();
        let answered = toasts(vcx).len() == n;
        nova_kit::motion::set_virtual_now(None);
        println!("NOVA849 {scale} {width} fits={fits} refused={refused} answered={answered} row={row:?} allow={allow:?}");
        assert!(fits && refused && answered, "{scale}x at {width}: fits {fits}, covered refused {refused}, settled answered {answered}: {said:?}");
    }

    #[test]
    fn every_scale_and_width_refuses_a_covered_allow_and_takes_a_settled_one() {
        let exe = std::env::current_exe().expect("the test binary");
        let name = format!("{}::one_setting", module_path!().split_once("::").expect("crate::path").1);
        let settings: Vec<(f32, f32)> = SCALES.iter().flat_map(|&s| WIDTHS.iter().map(move |&w| (s, w))).collect();
        let mut table = vec![];
        for batch in settings.chunks(4) {
            let kids: Vec<_> = batch
                .iter()
                .map(|&(s, w)| {
                    let kid = std::process::Command::new(&exe)
                        .args(["--exact", &name, "--nocapture", "--test-threads", "1"])
                        .env(ENV, format!("{s} {w}"))
                        .stdout(std::process::Stdio::piped())
                        .stderr(std::process::Stdio::piped())
                        .spawn()
                        .expect("the setting's process");
                    (s, w, kid)
                })
                .collect();
            for (s, w, kid) in kids {
                let out = kid.wait_with_output().expect("it ends");
                let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
                let line = text.lines().find(|l| l.starts_with("NOVA849 ")).map(str::to_string);
                assert!(text.contains("running 1 test"), "{s}x at {w}: the setting ran ({:?}): {text}", out.status);
                table.push((s, w, out.status.success(), line.unwrap_or_else(|| text.lines().filter(|l| l.contains("panicked") || l.contains("fits")).collect::<Vec<_>>().join(" | "))));
            }
        }
        for (s, w, ok, line) in &table {
            eprintln!("{s}x {w}: {} {line}", if *ok { "ok" } else { "FAILED" });
        }
        let bad: Vec<_> = table.iter().filter(|t| !t.2).collect();
        assert!(bad.is_empty(), "{} of {} settings failed: {bad:?}", bad.len(), table.len());
    }

    /// Review M2: at 1140 px the page beside the sidebar is narrower than the 880 column. Where a linked computer's
    /// question is listed (1048: Mission Control's Needs you, its one place) the column fits the page, so the row is
    /// whole in the page's scroller.
    #[gpui::test]
    fn at_1140_needs_you_with_the_question_fits_its_row_in_the_page(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let row_sel: &'static str = Box::leak(format!("wait-row-{}", super::super::device_question_row().id).into_boxed_str());
        {
            let route = super::super::scene(super::super::Preset::DeviceQuestion);
            let (_v, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
            vcx.simulate_resize(size(px(1140.), px(900.)));
            frames(vcx);
            let row = vcx.debug_bounds(row_sel).expect("the question's row");
            let page = nova_kit::u(nova_kit::units::SIDEBAR_W + 1.);
            assert!(row.left() >= page && row.right() <= px(1140.) - nova_kit::u(super::super::ui::PAGE_SIDE), "{row:?}");
            vcx.update(|w, _| w.remove_window());
        }
    }

    /// The deck's swipe on the kit's clock, at fixed frames.
    fn swipe_at(ms: u64, t0: std::time::Instant) {
        nova_kit::motion::set_virtual_now(Some(t0 + std::time::Duration::from_millis(ms)));
    }

    /// A decided card swipes out of the way. Frame by frame,
    /// 5 ms apart: a decided card leaves whole and opaque on the swipe spring, steadily off its way (the main action
    /// right, the other left, Later down), and is gone at 280 ms. The next card shows nothing until the decided one is two
    /// fifths of the way off, then comes up from the stack (below its place, a little smaller, unseen) and is at rest at
    /// 300 ms. The head's place and count hold until then.
    #[test]
    fn a_decided_card_leaves_whole_and_the_next_comes_up_once_it_is_clear() {
        use super::{Place, Swipe, Way, DECK_CLEAR};
        let t0 = std::time::Instant::now();
        let card = super::super::HomeState::preset(super::super::Preset::Waiting).waiting[0].clone();
        let (gone_at, rest_at) = (280, 300);
        assert_eq!(nova_kit::motion::spring::SWIPE.settle.as_millis() as u64, gone_at, "control: the swipe spring's spec time");
        assert_eq!((nova_kit::motion::SWIPE_RISE_AFTER + nova_kit::motion::ease::STEP.dur).as_millis() as u64, rest_at, "control: the rise's");
        for way in [Way::Right, Way::Left, Way::Down] {
            swipe_at(0, t0);
            let mut s = Swipe::new();
            s.decide(card.clone(), way, (0, 3), false);
            let along = |p: Place| match way {
                Way::Right => p.x,
                Way::Left => -p.x,
                Way::Down => p.down,
            };
            let (mut last, mut was) = (None::<Place>, Place::rising(0.));
            for ms in (0..=320).step_by(5) {
                swipe_at(ms, t0);
                let (top, gone, held) = s.frame();
                assert_eq!(gone.len(), usize::from(ms < gone_at), "{way:?} at {ms}: leaving until {gone_at} ms, then gone");
                if let Some((_, p)) = gone.first().cloned() {
                    assert_eq!((p.y, p.inset, p.fade), (0., 0., 1.), "{way:?} at {ms}: it leaves whole and opaque");
                    assert_eq!(if way == Way::Down { p.x } else { p.down }, 0., "{way:?} at {ms}: it moves its one way");
                    if let Some(l) = last {
                        assert!(along(p) > along(l), "{way:?} at {ms}: steadily on ({l:?} then {p:?})");
                    }
                    if along(p) < DECK_CLEAR {
                        assert_eq!(top.fade, 0., "{way:?} at {ms}: nothing of the next card shows while the decided one is {} off", along(p));
                    }
                    last = Some(p);
                }
                assert!(top.fade >= was.fade && top.y <= was.y && top.inset <= was.inset, "{way:?} at {ms}: the next card only comes up ({was:?} then {top:?})");
                match ms {
                    0 => assert_eq!((last, top), (Some(Place::REST), Place::rising(0.)), "{way:?}: from its place, the next one in the stack"),
                    80 => assert_eq!(top.fade, 0., "{way:?}: the next card starts at 80 ms"),
                    90 => assert!(top.fade > 0., "{way:?}: and is on its way by 90"),
                    _ => {}
                }
                assert_eq!(held, (ms < rest_at).then_some((0, 3)), "{way:?} at {ms}: the head holds its count until the next card settles");
                assert_eq!(top == Place::REST, ms >= rest_at, "{way:?} at {ms}: at rest from {rest_at} ms ({top:?})");
                was = top;
            }
            assert!(along(last.unwrap()) > 0.99, "{way:?}: its last frame is off the card: {last:?}");
            assert!(!s.moving(), "{way:?}: nothing moves after");
        }
        nova_kit::motion::set_virtual_now(None);
    }

    /// Deciding the next card mid-swipe never jumps: the card that was coming up leaves from where it stood and finishes
    /// coming up on its way, the first one carries on, the one after starts in the stack, and the head holds what it
    /// showed at the first decision. Under reduced motion every swap is instant, even one decided mid-swipe.
    #[test]
    fn deciding_mid_swipe_never_jumps_and_reduced_motion_swaps_at_once() {
        use super::{Place, Swipe, Way};
        let t0 = std::time::Instant::now();
        let rows = super::super::HomeState::preset(super::super::Preset::Waiting).waiting;
        let (a, b) = (rows[0].clone(), rows[1].clone());
        swipe_at(0, t0);
        let mut s = Swipe::new();
        s.decide(a.clone(), Way::Right, (0, 3), false);
        swipe_at(100, t0);
        let (rising, gone, _) = s.frame();
        assert!(rising.fade > 0. && rising.fade < 1. && rising.y > 0., "control: the next card is coming up at 100 ms ({rising:?})");
        let first = gone[0].1;
        s.decide(b.clone(), Way::Left, (0, 2), false);
        let (top, gone, held) = s.frame();
        assert_eq!(gone.len(), 2, "both cards are leaving");
        assert_eq!(gone[0].1, first, "the first carries on from where it was");
        assert_eq!(gone[1].1, Place { x: 0., ..rising }, "the second leaves from where it stood as it came up");
        assert_eq!(top, Place::rising(0.), "the one after starts in the stack");
        assert_eq!(held, Some((0, 3)), "the head still shows what it showed at the first decision");
        swipe_at(120, t0);
        let (_, gone, _) = s.frame();
        let p = gone[1].1;
        assert!(p.x < 0. && p.x > -0.3 && p.y < rising.y && p.fade > rising.fade, "and goes left from there, finishing coming up, no jump: {p:?}");
        swipe_at(100 + nova_kit::motion::ease::REVEAL.dur.as_millis() as u64, t0);
        let (_, gone, _) = s.frame();
        let p = gone[1].1;
        assert!(p.y == 0. && p.inset == 0. && (p.fade - 1.).abs() < 1e-6, "whole and opaque once it has finished coming up: {p:?}");
        s.decide(rows[2].clone(), Way::Down, (0, 1), true);
        let (top, gone, held) = s.frame();
        assert!(top == Place::REST && gone.is_empty() && held.is_none() && !s.moving(), "reduced motion mid-swipe: final at once");
        for way in [Way::Right, Way::Left, Way::Down] {
            swipe_at(0, t0);
            let mut s = Swipe::new();
            s.decide(a.clone(), way, (0, 3), true);
            let (top, gone, held) = s.frame();
            assert!(top == Place::REST && gone.is_empty() && held.is_none() && !s.moving(), "{way:?} under reduced motion: final at once");
        }
        nova_kit::motion::set_virtual_now(None);
    }
}

/// PR 861 review cases (round 3): a real cover drawn over the Needs you card, a control under its own tooltip, and a
/// row's clock across a cover at a fractional scale.
#[cfg(test)]
pub(crate) mod rv861 {
    use gpui::{canvas, div, point, px, size, Bounds, Context, InteractiveElement, IntoElement, Modifiers, ParentElement, Pixels, Render, StatefulInteractiveElement, Styled, TestAppContext, VisualTestContext, Window};
    use std::cell::Cell;
    use std::time::{Duration, Instant};

    thread_local! {
        pub static COVER: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
        pub static ANSWERED: Cell<u32> = const { Cell::new(0) };
    }

    /// A real cover, drawn last in the Needs you card: an occluding hitbox and a red fill at COVER (window px).
    pub fn cover() -> impl IntoElement {
        canvas(
            |_, window, _| COVER.get().map(|b| window.insert_hitbox(b, gpui::HitboxBehavior::BlockMouse)),
            |_, h, window, _| {
                if let Some(h) = h {
                    window.paint_quad(gpui::fill(h.bounds, gpui::red()));
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_0()
    }

    fn rhz(v: f32) -> f32 {
        (v.abs() - 0.5).ceil().copysign(v)
    }

    fn frames(vcx: &mut VisualTestContext) {
        for _ in 0..3 {
            vcx.run_until_parked();
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
        }
        vcx.run_until_parked();
    }

    /// Times the JUST_SHOWN refusal was raised: a repeat folds into the toast showing (1031), so rows are not counted.
    fn toasts(vcx: &mut VisualTestContext) -> u32 {
        vcx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_raised(super::JUST_SHOWN))
    }

    /// Click at `p`: (refused with JUST_SHOWN, answered).
    fn click(vcx: &mut VisualTestContext, p: gpui::Point<Pixels>) -> (bool, bool) {
        let (n, a) = (toasts(vcx), ANSWERED.get());
        vcx.simulate_click(p, Modifiers::none());
        vcx.run_until_parked();
        (toasts(vcx) > n, ANSWERED.get() > a)
    }

    /// A control with a kit tooltip: once the tooltip shows, a click a few px down-right inside the control.
    struct Tip(std::rc::Rc<Cell<u32>>);
    impl Render for Tip {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let n = self.0.clone();
            div().size_full().relative().child(
                div()
                    .id("rv-btn")
                    .absolute()
                    .left(px(100.))
                    .top(px(100.))
                    .w(px(120.))
                    .h(px(40.))
                    .on_click(move |_, _, _| n.set(n.get() + 1))
                    .tooltip(nova_kit::overlays::tooltip::Tooltip::text("A tip")),
            )
        }
    }

    #[gpui::test]
    fn rv_a_tooltip_never_eats_its_own_controls_click(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let n = std::rc::Rc::new(Cell::new(0));
        let (_v, vcx) = cx.add_window_view({
            let n = n.clone();
            move |_, _| Tip(n)
        });
        vcx.simulate_resize(size(px(800.), px(600.)));
        let draw = |vcx: &mut VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
            vcx.run_until_parked();
        };
        draw(vcx);
        vcx.simulate_mouse_move(point(px(140.), px(120.)), None, Modifiers::none());
        draw(vcx);
        vcx.simulate_click(point(px(146.), px(126.)), Modifiers::none());
        draw(vcx);
        assert_eq!(n.get(), 1, "control: no tooltip yet, the click counts");
        vcx.simulate_mouse_move(point(px(140.), px(120.)), None, Modifiers::none());
        vcx.executor().advance_clock(Duration::from_secs(2));
        draw(vcx);
        draw(vcx);
        // The tooltip is up at (141, 121); the hand drifts 6 px down-right, still on the control.
        vcx.simulate_mouse_move(point(px(146.), px(126.)), None, Modifiers::none());
        draw(vcx);
        vcx.simulate_click(point(px(146.), px(126.)), Modifiers::none());
        draw(vcx);
        assert_eq!(n.get(), 2, "the click on the control under its own tooltip went nowhere");
    }

    /// The device row's Deny X shows its tooltip; the person moves to Allow and clicks just after.
    #[gpui::test]
    fn rv_reading_the_x_tooltip_then_allow(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let device = super::super::device_question_row().id.to_string();
        let (row_sel, allow_sel, x_sel) = (format!("wait-row-{device}"), format!("wait-{device}-allow"), format!("wait-{device}-deny"));
        let bounds = |vcx: &mut VisualTestContext, q: &str| vcx.debug_bounds(Box::leak(q.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{q} drawn"));
        let route = super::super::scene(super::super::Preset::DeviceQuestion);
        let t0 = Instant::now();
        let at = |ms: u64| nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
        at(0);
        let (_v, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        vcx.simulate_resize(size(px(1404.), px(900.)));
        vcx.update(|w, _| w.activate_window());
        frames(vcx);
        let row = bounds(vcx, &row_sel);
        vcx.simulate_mouse_move(row.center(), None, Modifiers::none());
        for ms in [100, 300, 600, 900] {
            at(ms);
            frames(vcx);
        }
        let x = bounds(vcx, &x_sel);
        vcx.simulate_mouse_move(x.center(), None, Modifiers::none());
        at(1_000);
        frames(vcx);
        vcx.executor().advance_clock(Duration::from_secs(2));
        at(2_000);
        frames(vcx);
        let allow = bounds(vcx, &allow_sel);
        vcx.simulate_mouse_move(allow.center(), None, Modifiers::none());
        at(2_100);
        frames(vcx);
        at(2_300);
        frames(vcx);
        let soon = click(vcx, allow.center());
        at(3_000);
        frames(vcx);
        let later = click(vcx, allow.center());
        nova_kit::motion::set_virtual_now(None);
        eprintln!("RVTIP x={x:?} allow={allow:?} 300ms after the tooltip: {soon:?}; later: {later:?}");
        assert_eq!(soon, (false, true), "300 ms after reading the X's tooltip, a settled Allow was refused");
    }

    /// Round 3: at 1.5x and 1404 px the row's x is drawn at 396.6667 on one frame and 396.66666 on the next while a cover
    /// comes and goes and clicks draw toasts. Compared exactly, that restarted the row's clock, so a settled Allow after
    /// refused ones was refused too; the row's place is compared in device pixels.
    #[gpui::test]
    fn a_settled_click_after_refused_ones_answers_at_1_5x(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let s = 1.5;
        let device = super::super::device_question_row().id.to_string();
        let (row_sel, allow_sel) = (format!("wait-row-{device}"), format!("wait-{device}-allow"));
        let route = super::super::scene(super::super::Preset::DeviceQuestion);
        let t0 = Instant::now();
        let at = |ms: u64| nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
        at(0);
        let (_v, vcx) = cx.add_window_view(move |_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        vcx.simulate_scale_factor_change(s);
        vcx.simulate_resize(size(px(1404.), px(900.)));
        vcx.update(|w, _| w.activate_window());
        frames(vcx);
        let row = vcx.debug_bounds(Box::leak(row_sel.into_boxed_str())).expect("the row is drawn");
        let allow = vcx.debug_bounds(Box::leak(allow_sel.into_boxed_str())).expect("Allow is drawn");
        at(700);
        frames(vcx);
        let first = click(vcx, allow.center());
        // A cover one device pixel over the row's top, then gone: the clicks while it is there and 100 ms after are
        // refused; 600 ms after it went, the row is settled.
        let (l, t) = (rhz(f32::from(row.left()) * s), rhz(f32::from(row.top()) * s));
        at(2_000);
        COVER.set(Some(Bounds::from_corners(point(px((l + 20.) / s), px((t - 4.) / s)), point(px((l + 80.) / s), px((t + 1.) / s)))));
        frames(vcx);
        at(2_600);
        frames(vcx);
        let during = click(vcx, allow.center());
        COVER.set(None);
        frames(vcx);
        at(2_700);
        frames(vcx);
        let soon = click(vcx, allow.center());
        at(3_300);
        frames(vcx);
        let settled = click(vcx, allow.center());
        nova_kit::motion::set_virtual_now(None);
        assert_eq!([first, during, soon, settled], [(false, true), (true, false), (true, false), (false, true)], "plain, covered, 100 ms after, 600 ms after");
    }
}
