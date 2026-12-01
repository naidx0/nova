//! Usage > Limits (usage-truth slice 9, after T3 Code's limits view, Max's shot Nov 23 15:23): a section per account, a
//! card per window with the big percent used, its pace trend, a bar of what is used in the provider's colour, the
//! even-pace tick and the reset chip; a click opens the window's detail. Coordinator on pop4: used everywhere, as the
//! footer's pill and popover say it (was the percent left, its bar filled by what was left and the used share hatched).
//!
//! The view draws `Api::account_limits()` (enabled accounts, a window each with its label as given), read with the plans
//! when Usage opens.

use gpui::{div, AnyElement, App, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::seq_shell::accounts::{LimitState, NoNumber};
use nova_data::seq_usage::ProbeReason;
use nova_kit::icons::icon;
use nova_kit::overlays::{self, AnchorSlot, Overlay, Placement, Tooltip};
use nova_kit::typeface::{label, parted, Role, SEP};
use nova_kit::units::{sp_2, sp_4, sp_6, sp_8, sp_12};
use nova_kit::{u, ActiveTheme};

use crate::pages::foundations::usage_corner::{self, Entry};

pub use nova_data::seq_shell::accounts::AccountLimits;
pub use nova_data::seq_usage::{LimitKind as WindowKind, Window as LimitWindow};

/// Where spending stands against the window's clock (T3 Code's `paceOf`: five points either way is on pace).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    Ahead,
    On,
    Under,
}

impl Pace {
    fn glyph(self) -> &'static str {
        match self {
            Pace::Ahead => "trending-up",
            Pace::On => "gauge",
            Pace::Under => "trending-down",
        }
    }
    fn words(self) -> &'static str {
        match self {
            Pace::Ahead => "Ahead of pace: spending faster than the window elapses",
            Pace::On => "On pace with the window",
            Pace::Under => "Under pace: headroom left for the rest of the window",
        }
    }
}

/// The share of the window still to run, in percent (where the even-pace tick sits on a bar of what is left), and the
/// trend. `None` without a reset time or a length (kind `Other`).
pub fn pace(w: &LimitWindow, now_ms: i64) -> Option<(f32, Pace)> {
    let (resets, len) = (w.resets_at?, w.window_mins? as f64 * 60_000.0);
    if len <= 0.0 {
        return None;
    }
    let elapsed = ((len - (resets - now_ms) as f64) / len).clamp(0.0, 1.0);
    let gap = w.used_pct - elapsed * 100.0;
    let trend = if gap > 5.0 {
        Pace::Ahead
    } else if gap < -5.0 {
        Pace::Under
    } else {
        Pace::On
    };
    Some((((1.0 - elapsed) * 100.0).round() as f32, trend))
}

/// Where the even-pace tick's centre sits on a bar `width` wide, `at` percent along (T3 Code's `paceMarkStyles` and
/// `usePaceMark`): clamped half a gap inside each end, so the tick stays in the bar at 0% and 100%; below a gap's
/// width (6 px) there is no room, and the bar draws neither the gap nor the tick.
pub fn tick_x(width: f32, at: f32) -> Option<f32> {
    (width >= TICK_GAP).then(|| (at / 100.0 * width).clamp(TICK_GAP / 2.0, width - TICK_GAP / 2.0))
}

/// The card's one plain line under its percent (Max, Nov 23 2026: whether he is on pace for his plan at this point
/// in the window): on pace; ahead, with when the window runs out at this rate; or under, with the share to spare and
/// the reset to spend it by. `None` with no pace (no reset or no length).
pub fn pace_line(w: &LimitWindow, now_ms: i64) -> Option<String> {
    let (tick, p) = pace(w, now_ms)?;
    let resets = w.resets_at?;
    if left(w) == 0 {
        // Nothing left to pace: when it comes back.
        return Some(format!("Used up \u{2014} it resets {}", clock_from(resets, now_ms)));
    }
    Some(match p {
        Pace::On => "On pace".into(),
        Pace::Ahead => {
            // The rate so far, carried on: the time the rest lasts.
            let len = w.window_mins? as f64 * 60_000.0;
            let spent_ms = (len - (resets - now_ms) as f64).max(60_000.0);
            let rest_min = ((100.0 - w.used_pct).max(0.0) * spent_ms / w.used_pct / 60_000.0).round() as i64;
            format!("Ahead of pace \u{2014} at this rate it runs out in {}", span(rest_min))
        }
        Pace::Under => format!("{}% spare \u{2014} use it before {}", (left(w) as f32 - tick).round().max(0.0), clock_from(resets, now_ms)),
    })
}

/// The pace line's two clauses, split at its dash: the pace ("11% spare \u{2014}") and what to do by when ("use it before
/// Mon 10:37 PM"), so the second wraps under the first when the card is narrow. "On pace" is one clause.
pub fn pace_parts(line: &str) -> (String, Option<String>) {
    match line.split_once(" \u{2014} ") {
        Some((a, b)) => (format!("{a} \u{2014}"), Some(b.to_string())),
        None => (line.to_string(), None),
    }
}

/// The pace line as drawn: its two clauses side by side while they fit, the reset clause wrapping under the pace when
/// they do not ([`pace_parts`]).
pub fn pace_row(key: &str, line: &str, t: &nova_kit::Theme) -> gpui::Div {
    let (k, k2, k3) = (key.to_string(), key.to_string(), key.to_string());
    let (lead, tail) = pace_parts(line);
    div()
        .debug_selector(move || format!("limits-pace-line-{k}"))
        .flex()
        .flex_wrap()
        .gap_x(u(sp_2))
        .child(label(lead, Role::META, t.text2).debug_selector(move || format!("limits-pace-lead-{k2}")))
        .children(tail.map(|tail| label(tail, Role::META, t.text2).debug_selector(move || format!("limits-pace-tail-{k3}"))))
}

/// The bar's hover, in T3 Code's words: what is used and how much of the window is left, then what the tick means.
pub fn bar_tip(w: &LimitWindow, now_ms: i64) -> String {
    match pace(w, now_ms) {
        Some((tick, _)) => format!("{}% used{SEP}{tick}% of the window left. The line is where even spending would be.", used(w)),
        None => format!("{}% used", used(w)),
    }
}

/// A reset as the card's line names it: within six days its day and time ("Sat 3:05 PM"), further off its date
/// ("Dec 12"), so a monthly reset never reads as this week's.
fn clock_from(ms: i64, now_ms: i64) -> String {
    if ms - now_ms <= 6 * D * 60_000 {
        return clock(ms);
    }
    let z = nova_data::jiff::Timestamp::from_millisecond(ms).map(|ts| ts.to_zoned(nova_data::jiff::tz::TimeZone::system()));
    z.map(|z| z.strftime("%b %-d").to_string()).unwrap_or_default()
}

/// A moment as the detail writes it: "Sat 3:05 PM", in the system's zone.
fn clock(ms: i64) -> String {
    let z = nova_data::jiff::Timestamp::from_millisecond(ms).map(|ts| ts.to_zoned(nova_data::jiff::tz::TimeZone::system()));
    z.map(|z| z.strftime("%a %-I:%M %p").to_string()).unwrap_or_default()
}

/// Percent left, rounded, 0 to 100.
pub fn left(w: &LimitWindow) -> u8 {
    (100.0 - w.used_pct).round().clamp(0.0, 100.0) as u8
}

/// Percent used, rounded, 0 to 100: the card's number, as the footer's popover says it.
pub fn used(w: &LimitWindow) -> u8 {
    w.used_pct.round().clamp(0.0, 100.0) as u8
}

/// When a card's number was read, when that is too long ago to show it as current: `None` for a number read within
/// `FRESH_FOR`. Per window, since one event refreshes only the windows it names (a `rate_limit_event` with only
/// `rateLimitType`, a log's "limit reached" line), and the account's newest reading says nothing of the others.
pub fn as_of(state: &LimitState, w: &LimitWindow, now_ms: i64) -> Option<i64> {
    match state {
        LimitState::Unknown { .. } => None,
        _ => Some(w.observed_at).filter(|at| now_ms - at > nova_data::seq_shell::accounts::FRESH_FOR),
    }
}

/// "18d 6h", "2h 5m", "54m": the time to a reset.
pub fn span(min: i64) -> String {
    let (d, h, m) = (min / 1440, min % 1440 / 60, min % 60);
    match (d, h) {
        (0, 0) => format!("{m}m"),
        (0, _) => format!("{h}h {m}m"),
        _ => format!("{d}d {h}h"),
    }
}

/// Why an unknown account has no number, in words.
pub fn why_text(why: NoNumber) -> &'static str {
    match why {
        NoNumber::NeverRead => "Not read yet",
        NoNumber::Lapsed => "Reset since the last reading",
        NoNumber::Stale => "Last read over a day ago",
        NoNumber::Probe(r) => usage_corner::none_text(Some(r)),
    }
}

/// The provider's name over its section.
fn provider_name(id: &str) -> String {
    match id {
        "claude" => "Claude".into(),
        "codex" => "Codex".into(),
        "antigravity" => "Antigravity".into(),
        "cursor" => "Cursor".into(),
        other => {
            let mut c = other.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

const H: i64 = 60;
const D: i64 = 24 * H;

/// The sample accounts, as Max's shot has them: Codex's month (read three hours ago), Claude's session and weeks,
/// and Antigravity's Gemini (review 12: Gemini CLI is listed nowhere; Antigravity is Google's entry).
pub fn sample(now_ms: i64) -> Vec<AccountLimits> {
    let w = |id: &str, kind: WindowKind, label: &str, used: f64, resets_min: Option<i64>, mins: Option<u32>| LimitWindow {
        id: id.into(),
        kind,
        label: label.into(),
        used_pct: used,
        resets_at: resets_min.map(|m| now_ms + m * 60_000),
        window_mins: mins,
        observed_at: now_ms - 2 * 60_000,
    };
    let acc = |id: &str, provider: &str, label: &str, plan: &str, state: LimitState, windows: Vec<LimitWindow>| AccountLimits {
        account_id: id.into(),
        provider: provider.into(),
        account_label: label.into(),
        plan: Some(plan.into()),
        state,
        reason: None,
        windows,
    };
    let (week, five_h) = (Some(7 * 24 * 60), Some(5 * 60));
    let as_of = now_ms - 3 * 60 * 60_000;
    vec![
        acc(
            "acc_codex_personal",
            "codex",
            "Personal",
            "ChatGPT Pro",
            LimitState::AsOf { observed_at: as_of },
            vec![LimitWindow { observed_at: as_of, ..w("monthly", WindowKind::Monthly, "Monthly", 33.0, Some(18 * D + 6 * H), Some(30 * 24 * 60)) }],
        ),
        acc(
            "acc_claude_work",
            "claude",
            "Work",
            "Max 20x",
            LimitState::Fresh,
            vec![
                w("session", WindowKind::Session, "Session", 71.0, Some(54), five_h),
                w("weekly", WindowKind::Weekly, "Weekly", 20.0, Some(2 * D + 15 * H), week),
                w("weekly-fable", WindowKind::Weekly, "Weekly | Fable", 7.0, Some(2 * D + 15 * H), week),
            ],
        ),
        acc(
            "acc_antigravity",
            "antigravity",
            "Google",
            "Pro",
            LimitState::Fresh,
            vec![
                w("gemini-5h", WindowKind::Session, "Gemini | 5-hour", 0.0, None, five_h),
                w("gemini-weekly", WindowKind::Weekly, "Gemini | Weekly", 100.0, Some(4 * D + 13 * H), week),
                w("credit", WindowKind::Other, "Monthly credit limit", 40.0, Some(9 * D), None),
            ],
        ),
    ]
}

/// The accounts the view draws: the sample, or on the person's data what `Api::account_limits` read.
pub fn accounts(real: bool, read: &[AccountLimits], now_ms: i64) -> Vec<AccountLimits> {
    if real {
        read.iter().filter(|a| !crate::pages::settings::providers::retired(&a.provider)).cloned().collect()
    } else {
        sample(now_ms)
    }
}

const CARD_R: f32 = 20.0;
const CARD_PAD: f32 = 16.0;
const BAR_H: f32 = 32.0;
const BAR_R: f32 = 10.0;
/// The card's left column, the label and the big number (T3 Code's 11rem).
const LEFT_W: f32 = 176.0;
/// The figure's share of a card's width.
const FIGURE_SHARE: f32 = 0.36;
/// The even-pace tick, the cut around it, and how far it sits in from the bar's top and bottom.
const TICK_W: f32 = 2.0;
const TICK_GAP: f32 = 6.0;
const TICK_INSET: f32 = 2.0;
const TICK_H: f32 = BAR_H - 2.0 * TICK_INSET;
/// The reset chip at the bar's end (T3 Code's: 6 by 2, corner 6), in from the bar's end by 8.
const CHIP_PAD_X: f32 = 6.0;
const CHIP_PAD_Y: f32 = 2.0;
const CHIP_R: f32 = 6.0;
const CHIP_IN: f32 = 8.0;
/// The detail's label column.
const DETAIL_KEY_W: f32 = 72.0;
pub const DETAIL_W: f32 = 288.0;
const NUMBER: Role = Role { weight: gpui::FontWeight::SEMIBOLD, ..Role::STAT };

/// The Limits view: a section per account, a card per window (an unknown account only its reason), then the one quiet
/// line for accounts with no limit data (the Plan limits rows' own words).
/// `plans` gives each section head its one-click switch ([`usage_corner::use_mark`]).
pub fn body(accounts: &[AccountLimits], quiet: &[Entry], plans: &[Entry], now_ms: i64, cx: &mut App) -> Vec<AnyElement> {
    let t = cx.theme().clone();
    let mut out: Vec<AnyElement> = Vec::new();
    for a in accounts {
        let head = div()
            .flex()
            .items_center()
            .gap(u(sp_4))
            .child(crate::pages::settings::ui::brand(&a.provider, 16., cx))
            .child(label(provider_name(&a.provider), Role::NAME, t.text1))
            .child(label(a.account_label.clone(), Role::SECONDARY, t.text3))
            .children(plans.iter().find(|e| e.id == a.account_id).and_then(|e| usage_corner::use_mark(e, cx)));
        let id = a.account_id.clone();
        let mut section = div().debug_selector(move || format!("limits-section-{id}")).flex().flex_col().gap(u(sp_6)).child(head);
        match &a.state {
            // Unknown (slice 3): no windows and no number, only the reason.
            LimitState::Unknown { why } => {
                let id = a.account_id.clone();
                section = section.child(
                    frame(cx)
                        .debug_selector(move || format!("limits-unknown-{id}"))
                        .child(label(why_text(*why), Role::SECONDARY, t.text3)),
                );
            }
            state => {
                for w in &a.windows {
                    section = section.child(card(a, w, as_of(state, w, now_ms), now_ms, cx));
                }
            }
        }
        out.push(section.into_any_element());
    }
    let rest = usage_corner::account_rows(quiet, cx);
    if !rest.is_empty() {
        out.push(div().flex().flex_col().children(rest).into_any_element());
    }
    out
}

/// A card's outline: hairline, corner 20, padding 16, no fill (T3 Code's card on the page's ground).
fn frame(cx: &App) -> gpui::Div {
    let t = cx.theme();
    div().relative().flex().items_center().gap(u(sp_12)).p(u(CARD_PAD)).rounded(u(CARD_R)).border(nova_kit::units::hair(1.)).border_color(t.hairline)
}

fn card(a: &AccountLimits, w: &LimitWindow, as_of: Option<i64>, now_ms: i64, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let key = format!("{}-{}", a.account_id, w.id);
    let left_pct = left(w);
    let pace = pace(w, now_ms);
    let colour = usage_corner::meter_ink(left_pct as f32 / 100.0, &a.provider, &t);
    let trend = pace.map(|(_, p)| {
        let k = key.clone();
        div().id(SharedString::from(format!("limits-trend-{key}"))).debug_selector(move || format!("limits-trend-{k}")).tooltip(Tooltip::text(p.words())).child(icon(p.glyph(), 14., t.text3))
    });
    let used_pct = used(w);
    let k = key.clone();
    let number = div().child(label(format!("{used_pct}%"), NUMBER, t.text1).debug_selector(move || format!("limits-used-{k}:{used_pct}%")));
    // AsOf: the number stands, read a while ago; its time shows on hover.
    let number = match as_of {
        Some(at) => {
            let k = key.clone();
            number
                .id(SharedString::from(format!("limits-asof-{key}")))
                .debug_selector(move || format!("limits-asof-{k}"))
                .tooltip(Tooltip::text(format!("As of {} ago", span((now_ms - at).max(0) / 60_000))))
                .into_any_element()
        }
        None => number.into_any_element(),
    };
    // The figure takes a share of the card (every card on the page is one width, so the bars still line up), never
    // under LEFT_W: wide, the pace line keeps one row; narrow, its reset clause wraps under it.
    let figure = div()
        .w(gpui::relative(FIGURE_SHARE))
        .min_w(u(LEFT_W))
        .flex_none()
        .flex()
        .flex_col()
        .gap(u(sp_2))
        // The core's label in its parts, never a middle dot ("Weekly | Fable").
        .child(parted(crate::chat::details::window_words(&w.label), Role::NAME, t.text1))
        .child(div().flex().items_baseline().gap(u(sp_4)).child(number).child(div().flex().items_center().gap(u(sp_4)).child(label("used", Role::SECONDARY, t.text3)).children(trend)))
        .children(pace_line(w, now_ms).map(|line| pace_row(&key, &line, &t)));
    let slot = AnchorSlot::new();
    let (probe, at) = (slot.probe(), slot);
    let (detail_a, detail_w) = (a.clone(), w.clone());
    // The even-pace tick where even spending would have used the window by now (`pace` gives what is left of it).
    let bar = bar(&key, used_pct, pace.map(|p| 100.0 - p.0), w.resets_at.map(|r| (r - now_ms).max(0) / 60_000), colour, cx)
        .id(SharedString::from(format!("limits-bar-{key}")))
        .tooltip(Tooltip::text(bar_tip(w, now_ms)))
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            let Some(anchor) = at.rect(cx) else { return };
            let (a, w) = (detail_a.clone(), detail_w.clone());
            let o = Overlay::popover("limits-detail", anchor, Placement::MENU, move |_, cx| detail(&a, &w, now_ms, cx));
            overlays::open(o, window, cx);
        });
    let k = key.clone();
    frame(cx).debug_selector(move || format!("limits-card-{k}")).child(figure).child(div().relative().flex_1().min_w_0().child(bar).child(probe)).into_any_element()
}

/// The bar: what is used from the start in the provider's colour, the even-pace tick in a cut of the ground, and the
/// reset chip at the end.
fn bar(key: &str, used_pct: u8, tick_at: Option<f32>, resets_in_min: Option<i64>, colour: gpui::Hsla, cx: &App) -> gpui::Div {
    let t = cx.theme().clone();
    let share = used_pct as f32 / 100.0;
    let (k, kf) = (key.to_string(), key.to_string());
    let mut b = div()
        .debug_selector(move || format!("limits-bar-{k}"))
        .relative()
        .w_full()
        .h(u(BAR_H))
        .rounded(u(BAR_R))
        .overflow_hidden()
        .bg(t.fill)
        .child(div().debug_selector(move || format!("limits-fill-{kf}")).absolute().top_0().left_0().h_full().w(gpui::relative(share)).rounded(u(BAR_R)).bg(colour.opacity(0.55)));
    if let Some(at) = tick_at {
        let (ground, ink) = (t.bg, t.text1);
        let k = key.to_string();
        // Placed at paint, where the bar's width is known: T3 Code's clamp and its 6 px floor ([`tick_x`]).
        let mark = gpui::canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let Some(x) = tick_x(f32::from(b.size.width), at) else { return };
                let (x, top, h) = (f32::from(b.left()) + x, b.top(), b.size.height);
                let gap = gpui::Bounds::new(gpui::point(gpui::px(x - TICK_GAP / 2.0), top), gpui::size(gpui::px(TICK_GAP), h));
                window.paint_quad(gpui::fill(gap, ground));
                let tick = gpui::Bounds::new(
                    gpui::point(gpui::px(x - TICK_W / 2.0), top + gpui::px(TICK_INSET)),
                    gpui::size(gpui::px(TICK_W), gpui::px(TICK_H)),
                );
                window.paint_quad(gpui::fill(tick, ink).corner_radii(gpui::px(TICK_W / 2.0)));
            },
        )
        .size_full();
        b = b.child(div().debug_selector(move || format!("limits-tick-{k}")).absolute().top_0().left_0().size_full().child(mark));
    }
    if let Some(min) = resets_in_min {
        let k = key.to_string();
        b = b.child(
            div().absolute().top_0().right(u(CHIP_IN)).h_full().flex().items_center().child(
                div()
                    .debug_selector(move || format!("limits-reset-{k}"))
                    .flex()
                    .items_center()
                    .gap(u(sp_2))
                    .px(u(CHIP_PAD_X))
                    .py(u(CHIP_PAD_Y))
                    .rounded(u(CHIP_R))
                    .bg(t.bg.opacity(0.85))
                    .child(icon("refresh", 12., t.text1))
                    .child(label(span(min), Role::BADGE, t.text1)),
            ),
        );
    }
    b
}

/// A window's detail, as T3 Code's: the account and plan, then Left, Resets, Even pace and Checked.
fn detail(a: &AccountLimits, w: &LimitWindow, now_ms: i64, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let row = |k: &'static str, v: String| div().flex().gap(u(sp_6)).child(div().w(u(DETAIL_KEY_W)).flex_none().child(label(k, Role::META, t.text3))).child(parted(v, Role::META, t.text1));
    let mut rows = div().flex().flex_col().gap(u(sp_2)).pt(u(sp_6)).border_t(nova_kit::units::hair(1.)).border_color(t.hairline);
    rows = rows.child(row("Used", format!("{}%", used(w))));
    if let Some(r) = w.resets_at {
        rows = rows.child(row("Resets", format!("{}{SEP}in {}", clock(r), span((r - now_ms).max(0) / 60_000))));
    }
    if let Some((tick, _)) = pace(w, now_ms) {
        rows = rows.child(row("Even pace", format!("{tick}% left by now")));
    }
    rows = rows.child(row("Checked", format!("{} ago", span((now_ms - w.observed_at).max(0) / 60_000))));
    div()
        .debug_selector(|| "limits-detail".into())
        .w(u(DETAIL_W))
        .p(u(sp_6))
        .flex()
        .flex_col()
        .gap(u(sp_6))
        .child(
            div()
                .flex()
                .items_center()
                .gap(u(sp_4))
                .child(crate::pages::settings::ui::brand(&a.provider, 16., cx))
                .child(label(a.account_label.clone(), Role::NAME, t.text1))
                .child(parted(format!("{}{SEP}{}", provider_name(&a.provider), crate::chat::details::window_words(&w.label)), Role::META, t.text3)),
        )
        .children(a.plan.clone().map(|p| row("Plan", p)))
        .child(rows)
        .into_any_element()
}

/// The view's refresh, the Usage popover's own (Max, Nov 30 00:41: "The same refresh goes on Home > Usage"): every
/// provider's limits read again now ([`usage_corner::refresh_limits`]), and the usage store with them.
pub fn refresh(window: &mut Window, cx: &mut App) {
    usage_corner::refresh_limits(cx);
    if cx.global::<super::HomeState>().real {
        super::real::reread_usage(cx);
    }
    window.refresh();
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Row(f32);
    impl gpui::Render for Row {
        fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            div().w(u(self.0)).child(pace_row("k", "11% spare \u{2014} use it before Mon 10:37 PM", cx.theme()))
        }
    }

    /// Usage pace (Nov 23 2026): the pace line keeps its two clauses on one row in a box that holds them and wraps the
    /// reset clause under the pace, at the line's left, in one that does not.
    #[gpui::test]
    fn the_pace_line_keeps_one_row_when_wide_and_wraps_when_narrow(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        for (width, wraps) in [(400.0, false), (160.0, true)] {
            let (_v, cx) = cx.add_window_view(move |_, _| Row(width));
            cx.run_until_parked();
            let (lead, tail) = (cx.debug_bounds("limits-pace-lead-k").unwrap(), cx.debug_bounds("limits-pace-tail-k").unwrap());
            if wraps {
                assert!(tail.top() >= lead.bottom(), "{width} px: the reset clause wraps under the pace");
                assert_eq!(tail.left(), lead.left(), "{width} px: it starts at the line's left");
            } else {
                assert_eq!(tail.top(), lead.top(), "{width} px: one row");
                assert!(tail.left() > lead.right(), "{width} px: side by side");
            }
        }
    }

    /// T3 Code's pace: the tick sits at the share of the window still to run, and the trend is five points either way
    /// of spending evenly; a window with no reset or no length (kind `Other`) has neither.
    #[test]
    fn pace_tick_and_trend_follow_the_window_clock() {
        let now = 1_000_000_000_000;
        let w = |used: f64, resets_min: Option<i64>, mins: Option<u32>| LimitWindow {
            id: "w".into(),
            kind: if mins.is_some() { WindowKind::Session } else { WindowKind::Other },
            label: "W".into(),
            used_pct: used,
            resets_at: resets_min.map(|m| now + m * 60_000),
            window_mins: mins,
            observed_at: now,
        };
        // A 100-minute window with 25 minutes to run: three quarters gone, so even spending has used 75%.
        assert_eq!(pace(&w(75.0, Some(25), Some(100)), now), Some((25.0, Pace::On)));
        assert_eq!(pace(&w(80.0, Some(25), Some(100)), now), Some((25.0, Pace::On)), "five points over is still on pace");
        assert_eq!(pace(&w(81.0, Some(25), Some(100)), now), Some((25.0, Pace::Ahead)));
        assert_eq!(pace(&w(69.0, Some(25), Some(100)), now), Some((25.0, Pace::Under)));
        // The clock clamps: a reset already past is the whole window gone, a reset beyond the length none of it.
        assert_eq!(pace(&w(0.0, Some(-5), Some(100)), now).map(|p| p.0), Some(0.0));
        assert_eq!(pace(&w(0.0, Some(500), Some(100)), now).map(|p| p.0), Some(100.0));
        for none in [w(10.0, None, Some(100)), w(10.0, Some(25), None), w(10.0, Some(25), Some(0))] {
            assert_eq!(pace(&none, now), None);
        }
        assert_eq!((left(&w(33.4, None, None)), left(&w(120.0, None, None))), (67, 0));
        // Over a virtual clock: a 300-minute window read every 10 minutes while spending at an even, a fast and a slow
        // rate. The class, the tick and the card's line follow from the clock alone, at every reading.
        let len = 300;
        for (rate, name) in [(1.0, "even"), (1.4, "fast"), (0.5, "slow")] {
            for gone in (0..=len).step_by(10) {
                let elapsed = gone as f64 / len as f64 * 100.0;
                let used = (elapsed * rate).min(100.0);
                let win = w(used, Some((len - gone) as i64), Some(len as u32));
                let (tick, class) = pace(&win, now).expect("a timed window has a pace");
                assert_eq!(tick, (100.0 - elapsed).round() as f32, "{name} at {gone}m: the tick is the share still to run");
                let want = if used - elapsed > 5.0 { Pace::Ahead } else if used - elapsed < -5.0 { Pace::Under } else { Pace::On };
                assert_eq!(class, want, "{name} at {gone}m");
                let line = pace_line(&win, now).unwrap();
                match class {
                    _ if left(&win) == 0 => assert!(line.starts_with("Used up"), "{name} at {gone}m: {line}"),
                    Pace::On => assert_eq!(line, "On pace"),
                    Pace::Ahead => {
                        let rest = ((100.0 - used) * gone as f64 / used).round() as i64;
                        assert_eq!(line, format!("Ahead of pace \u{2014} at this rate it runs out in {}", span(rest)), "{name} at {gone}m");
                    }
                    Pace::Under => {
                        let spare = (left(&win) as f32 - tick).round();
                        assert!(spare > 5.0 && line.starts_with(&format!("{spare}% spare \u{2014} use it before ")), "{name} at {gone}m: {line}");
                    }
                }
                // The tick on bars from too narrow to wide: none under 6 px, else at its share, half a gap inside each end.
                for width in [0.0, 5.9, 6.0, 40.0, 600.0] {
                    let x = tick_x(width, tick);
                    if width < 6.0 {
                        assert_eq!(x, None, "{width} px: no room for the gap");
                    } else {
                        let x = x.unwrap();
                        assert!((3.0..=width - 3.0).contains(&x), "{width} px at {tick}%: {x} stays inside");
                        let free = tick / 100.0 * width;
                        if (3.0..=width - 3.0).contains(&free) {
                            assert_eq!(x, free, "{width} px at {tick}%: unclamped in the middle");
                        }
                    }
                }
            }
        }
        // Each class and both clamps were met: the sweep covers what it claims.
        let classes: Vec<Pace> = [(1.0, 150), (1.4, 150), (0.5, 150)]
            .iter()
            .map(|&(r, g)| pace(&w(g as f64 / 3.0 * r, Some(300 - g), Some(300)), now).unwrap().1)
            .collect();
        assert_eq!(classes, [Pace::On, Pace::Ahead, Pace::Under], "control: the rates meet every class");
        assert_eq!((tick_x(600.0, 0.0), tick_x(600.0, 100.0)), (Some(3.0), Some(597.0)), "control: both ends clamp");
        assert_eq!(pace_line(&w(10.0, None, Some(100)), now), None, "no reset, no line");
        let out = pace_line(&w(100.0, Some(60), Some(300)), now).unwrap();
        assert!(out.starts_with("Used up \u{2014} it resets "), "an empty window says when it comes back, not a pace: {out}");
        let far = pace_line(&w(1.0, Some(18 * D), Some(30 * D as u32)), now).unwrap();
        assert!(!far.contains(':'), "a reset 18 days off names its date, not a weekday and time: {far}");
        let near = pace_line(&w(1.0, Some(2 * D), Some(7 * D as u32)), now).unwrap();
        assert!(near.contains(':'), "a reset two days off names its day and time: {near}");
        // The line splits at its dash for wrapping, and the bar's hover reads T3 Code's words.
        assert_eq!(pace_parts("11% spare \u{2014} use it before Mon 10:37 PM"), ("11% spare \u{2014}".into(), Some("use it before Mon 10:37 PM".into())));
        assert_eq!(pace_parts("On pace"), ("On pace".into(), None));
        // Contract change (coordinator on pop4: used everywhere; was "25% left" first).
        assert_eq!(bar_tip(&w(75.0, Some(25), Some(100)), now), "75% used | 25% of the window left. The line is where even spending would be.");
        assert_eq!(bar_tip(&w(40.0, None, None), now), "40% used");
        assert_eq!((span(54), span(2 * 60 + 5), span(18 * 1440 + 6 * 60)), ("54m".to_string(), "2h 5m".to_string(), "18d 6h".to_string()));
    }

    /// A card's "as of" is its own window's reading, not the account's newest: a five-hour window just refreshed by a run
    /// leaves a weekly one read 20 hours ago marked as of then, never shown as current.
    #[test]
    fn a_window_read_long_ago_is_marked_as_of_its_own_reading() {
        let (now, hour) = (1_000_000_000_000, 3_600_000);
        let w = |observed_at: i64| LimitWindow {
            id: "w".into(),
            kind: WindowKind::Weekly,
            label: "Weekly".into(),
            used_pct: 40.0,
            resets_at: Some(now + 72 * hour),
            window_mins: Some(7 * 24 * 60),
            observed_at,
        };
        let fresh = nova_data::seq_shell::accounts::FRESH_FOR;
        let old = now - 20 * hour;
        assert_eq!(as_of(&LimitState::Fresh, &w(old), now), Some(old), "stale inside a fresh account");
        assert_eq!(as_of(&LimitState::Fresh, &w(now - 60_000), now), None, "a current window has none");
        assert_eq!(as_of(&LimitState::Fresh, &w(now - fresh), now), None, "the edge is still current");
        assert_eq!(as_of(&LimitState::AsOf { observed_at: now - 3 * hour }, &w(old), now), Some(old), "its own time");
    }
}
