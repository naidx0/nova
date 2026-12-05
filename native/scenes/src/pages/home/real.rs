//! Home on the person's store: the overview, what waits on them, what they answered, the pilots, this device,
//! usage from `usage.db`, and the control settings. Read once per change (backend.rs reloads it on the area's
//! events), never per frame.

use gpui::{App, SharedString, Window};
use nova_data::serde_json::{json, Value};
use nova_data::sequence_core::approval::Decision;
use nova_data::sequence_core::pilots::PilotState;
use nova_data::sequence_core::docs::DocItem;
use nova_data::sequence_core::home::HomeOverview;
use nova_data::sequence_core::sandboxes::{Sandbox as Place, SandboxKind, SandboxState};
use nova_data::sequence_core::teammates::Teammate;
use nova_data::sequence_core::waiting::{Answered, WaitingItem, WaitingKind};
use nova_data::seq_shell::peers::devices::{DeviceQuestion, QUESTION_GONE};
use nova_data::{jiff, seq_usage};
use nova_shell::Route;

use super::backend::{self, age, fail, mate, model_name, since, usage_model, who_of, Area, Back};
use super::data::{Asked, PilotStatus, Device, DocKind, DocRow, ModelUsage, Overview, Range, Sandbox, Series, WaitAction, WaitItem, WaitKind};
use super::ui::Who;
use super::platform::this_device;
use super::{Cap, HomeState, CAP_PRESET, SELECTS};
use crate::pages::foundations::usage_corner;

/// The store's words for the guardrail chips, in `GUARDRAILS` order.
pub const GUARD_WORDS: [&str; 5] = ["email", "spend", "delete", "publish", "install"];
/// The run timeout select's minutes, in `SELECTS` "timeout" order.
const TIMEOUTS: [u64; 5] = [15, 30, 45, 60, 120];
/// The parallel runs select's values.
const PARALLEL: [u64; 6] = [1, 2, 3, 4, 6, 8];
/// Internet in sandboxes, in `SELECTS` "internet" order.
const INTERNET: [&str; 3] = ["approved", "all", "none"];

fn pick_of(menu: &str) -> usize {
    SELECTS.iter().position(|(id, _)| *id == menu).unwrap_or(0)
}

/// The index of the largest option at or below `v` (a stored 5 parallel runs shows as 4).
fn at_or_below(options: &[u64], v: u64) -> usize {
    options.iter().rposition(|o| *o <= v).unwrap_or(0)
}

fn wait_item(w: WaitingItem, api: &nova_data::Api, roster: &[Teammate], now: i64) -> WaitItem {
    let kind = match w.kind {
        WaitingKind::Approval => WaitKind::Approval,
        WaitingKind::Merge => WaitKind::Merge,
        _ => WaitKind::Other,
    };
    // One plain line: where it is and how long it has waited; the store's full reason is the hover detail.
    let place = w.place.clone().filter(|p| !p.is_empty()).unwrap_or_else(|| w.who.clone());
    let at = match place.is_empty() {
        true => format!("Waiting {}", age(w.since, now)),
        false => format!("{place}, waiting {}", age(w.since, now)),
    };
    WaitItem {
        id: w.id.into(),
        kind,
        pilot: who_of(w.pilot.as_deref(), &w.who, roster),
        title: super::ui::one_line(&w.title).into(),
        body: (super::ui::one_line(&w.title) != w.title.trim()).then(|| w.title.clone().into()),
        at: at.into(),
        actions: w.actions.iter().map(|a| WaitAction { id: a.id.into(), label: a.label.into(), primary: a.primary }).collect(),
        hint: w.detail.map(Into::into),
        trend: w.thread_id.and_then(|t| api.ask_trend(t)),
    }
}

/// The workspace invites waiting for this person's answer, as Needs you rows ("ws:<invite>"): the friend asks in the
/// words People and the inbox use, with Decline then Join; the shared-workspace notice is the row's second line, said
/// before the yes as People says it. One that is joining or withdrawn waits on nobody here.
pub fn ws_waits(asks: &[crate::pages::settings::people::WsAsk]) -> Vec<WaitItem> {
    use nova_data::seq_shell::peers::ws_invites::{ws_sentence, WS_SHARED_NOTICE};
    let pending = asks.iter().filter(|a| a.state == "pending");
    pending
        .map(|a| WaitItem {
            id: format!("ws:{}", a.id).into(),
            kind: WaitKind::Other,
            pilot: Who::Person { initials: crate::chat::add::initials(&a.friend).into(), name: a.friend.clone().into(), fill: crate::people::fill(&a.from) },
            title: ws_sentence("pending", &a.friend, &a.workspace, &a.role).into(),
            body: None,
            at: WS_SHARED_NOTICE.into(),
            actions: vec![WaitAction { id: "decline".into(), label: "Decline".into(), primary: false }, WaitAction { id: "join".into(), label: "Join".into(), primary: true }],
            hint: None,
            trend: None,
        })
        .collect()
}

/// 636: a linked computer's question as one Needs you row: the Pilot made for that computer asks it, worded as it
/// arrived, with where the person asked and Deny then Allow, as core gives a local approval; never a third action.
pub(super) fn device_wait(q: &DeviceQuestion, place: Option<String>, roster: &[Teammate], now: i64) -> WaitItem {
    let pilot = roster.iter().find(|t| t.device.as_ref().is_some_and(|d| d.key == q.key)).map(|t| t.id.as_str());
    let place = place.filter(|p| !p.is_empty()).unwrap_or_else(|| q.name.clone());
    let at = match place.is_empty() {
        true => format!("Waiting {}", age(q.since, now)),
        false => format!("{place}, waiting {}", age(q.since, now)),
    };
    WaitItem {
        id: device_item(q).into(),
        kind: WaitKind::Approval,
        pilot: who_of(pilot, &q.name, roster),
        title: q.label.clone().into(),
        at: at.into(),
        actions: vec![
            WaitAction { id: "deny".into(), label: "Deny".into(), primary: false },
            WaitAction { id: "allow".into(), label: "Allow".into(), primary: true },
        ],
        hint: None,
        trend: None,
        body: None,
    }
}

/// How long a linked computer's question that just arrived refuses Allow: it may have been put under the pointer
/// as the person clicked the row it pushed down (review F2).
pub(super) const FRESH_MS: i64 = 500;
pub(super) const JUST_ARRIVED: &str = "That question just arrived. Read it, then answer.";

/// A device question's row id, with its words and arrival in it: an answer meant for what a row or sheet shows never
/// reaches another question asked under the same id (review N5). Composed only, never parsed back.
pub(super) fn device_item(q: &DeviceQuestion) -> String {
    let words = nova_data::sequence_core::proof::sha256_hex(q.label.as_bytes());
    format!("device:{}:{}:{}:{}:{words}", q.chat_id, q.run, q.id, q.since)
}

/// The chat the person asked in: the parent of the run's side thread.
fn asked_in(b: &Back, thread: Option<i64>) -> Option<String> {
    let ui = b.api.ui_store();
    let s = ui.lock().ok()?;
    let parent = s.thread(thread?).ok()??.parent_id?;
    Some(s.thread(parent).ok()??.title)
}

fn asked(a: Answered, roster: &[Teammate]) -> Asked {
    let title = super::ui::one_line(&a.title);
    let body = (title != a.title.trim()).then_some(a.title);
    Asked { pilot: who_of(a.pilot.as_deref(), &a.who, roster), title, answer: super::ui::one_line(&a.answer), body }
}

fn overview(o: &HomeOverview) -> Overview {
    let s = &o.stats;
    let due_soon = match s.due_soon {
        0 => "None due".to_string(),
        n => format!("{n} due soon"),
    };
    Overview {
        running: s.running as u32,
        pilots_running: s.pilots_running as u32,
        done_today: s.done_today as u32,
        merged_today: s.merged_today as u32,
        spend_today_usd: s.spend_today_usd,
        open_goals: s.open_goals as u32,
        due_soon: due_soon.into(),
    }
}

fn pilots(o: &HomeOverview, roster: &[Teammate]) -> Vec<PilotStatus> {
    o.pilots
        .iter()
        .map(|c| {
            let who = roster.iter().find(|t| t.id == c.status.id).map(mate).unwrap_or_else(|| who_of(None, &c.name, roster));
            let task: Option<SharedString> = match c.status.state {
                PilotState::Thinking | PilotState::Searching | PilotState::Reading | PilotState::Writing | PilotState::Working => {
                    Some(c.status.task.clone().unwrap_or_else(|| "Working".into()).into())
                }
                PilotState::Waiting => Some(c.status.task.clone().unwrap_or_else(|| "Needs you".into()).into()),
                PilotState::Error => Some(c.status.task.clone().unwrap_or_else(|| "Stopped on an error".into()).into()),
                PilotState::Done => Some(c.status.task.clone().unwrap_or_else(|| "Done".into()).into()),
                PilotState::Watching => Some(format!("Watching {}", c.status.watching).into()),
                PilotState::Paused => Some("Paused".into()),
                PilotState::HandingOff => Some(c.status.task.clone().map_or_else(|| "Handing off".to_string(), |t| format!("Handed on {t}")).into()),
                PilotState::Idle => None,
            };
            let working = task.is_some()
                && !matches!(c.status.state, PilotState::Watching | PilotState::Paused | PilotState::Error | PilotState::Done | PilotState::HandingOff);
            let meta = c.since.filter(|_| working).map(|t| nova_kit::platform::duration(((o.now - t).max(0) / 1000) as u32).into());
            PilotStatus { who, task, model: c.model.as_deref().filter(|m| !m.is_empty()).map(model_name), meta }
        })
        .collect()
}

/// "No runs", "1 run", "3 runs".
pub fn runs(n: usize) -> String {
    match n {
        0 => "No runs".to_string(),
        1 => "1 run".to_string(),
        n => format!("{n} runs"),
    }
}

/// Where work runs (`sandboxes_list`): this computer first, in the platform's words, then the others the store knows.
pub fn sandboxes(list: &[Place]) -> Vec<Sandbox> {
    list.iter()
        .map(|p| {
            let (device, name): (Device, SharedString) = match p.kind {
                SandboxKind::Local if p.id == nova_data::sequence_core::sandboxes::LOCAL => (Device::Laptop, this_device().into()),
                SandboxKind::Local => (Device::Laptop, p.name.clone().into()),
                SandboxKind::Device => (Device::MacMini, p.name.clone().into()),
                SandboxKind::Cloud => (Device::Cloud, p.name.clone().into()),
            };
            let status = match p.state {
                SandboxState::Ready => "Ready",
                SandboxState::Offline => "Offline",
                SandboxState::NeedsSetup => "Needs setup",
            };
            Sandbox { device, name, ready: p.state == SandboxState::Ready, status: status.into(), meta: runs(p.runs).into() }
        })
        .collect()
}

/// A doc's icon: a table for data, a page for html, a canvas for a drawing, a tool for an app, a spec for a file.
fn doc_kind(kind: &str) -> DocKind {
    match kind {
        "csv" => DocKind::Sheet,
        "html" | "page" => DocKind::Page,
        "svg" => DocKind::Canvas,
        "app" => DocKind::Tool,
        "file" => DocKind::Spec,
        _ => DocKind::Doc,
    }
}

/// The Docs tab's rows (`docs_list`): each opens the chat or DM it was written in; a canvas row names its project.
pub fn docs(items: &[DocItem], roster: &[Teammate], now: i64) -> Vec<DocRow> {
    items
        .iter()
        .map(|d| {
            let by = match d.who.as_str() {
                "person" => Who::me(),
                who => who_of(d.pilot.as_deref(), who, roster),
            };
            let (chat, to): (String, Option<Route>) = match (&d.dm, &d.chat, d.thread_id) {
                // A removed Pilot's DM, or another computer's, is no DM here (862): it opens as its thread.
                (Some(c), _, Some(t)) if !crate::real::here(roster, c) => (format!("DM, {}", by.name()), Some(Route::Channel(crate::real::thread_key(t).into()))),
                (Some(c), _, _) => (format!("DM, {}", by.name()), Some(Route::Dm(c.clone().into()))),
                (None, Some(chat), Some(t)) => (chat.clone(), Some(Route::Channel(crate::real::thread_key(t).into()))),
                (None, None, Some(t)) => (String::new(), Some(Route::Channel(crate::real::thread_key(t).into()))),
                (None, _, None) => (d.project.replace('\\', "/").rsplit('/').next().unwrap_or_default().to_string(), None),
            };
            // A chat's title is often its first message: one line of it, as every row title.
            let (name, chat) = (super::ui::one_line(&d.title), super::ui::one_line(&chat));
            DocRow { id: d.id.clone().into(), kind: doc_kind(&d.kind), name: name.into(), chat: chat.into(), by, edited: since(d.edited_at, now).into(), to, preview: d.preview.clone().into() }
        })
        .collect()
}

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// The calendar days of `range`, oldest first, ending today.
fn range_days(range: Range, today: jiff::civil::Date) -> Vec<jiff::civil::Date> {
    (0..range.days()).rev().filter_map(|i| today.checked_sub(jiff::Span::new().days(i)).ok()).collect()
}

/// Daily spend for the range's days ending today (7, 30 or 90), from the usage store's daily rollup:
/// `(day "YYYY-MM-DD", usd)` pairs, any order.
pub fn series(range: Range, today: jiff::civil::Date, daily: &[(String, f64)]) -> Series {
    let on = |d: jiff::civil::Date| daily.iter().filter(|(k, _)| *k == d.to_string()).map(|(_, v)| *v).sum::<f64>();
    let points: Vec<(SharedString, f64)> = range_days(range, today)
        .into_iter()
        .map(|d| {
            let name: SharedString = if range == Range::Week { WEEKDAYS[d.weekday().to_monday_zero_offset() as usize].into() } else { d.day().to_string().into() };
            (name, on(d))
        })
        .collect();
    let total_usd = points.iter().map(|p| p.1).sum();
    let highlight = (!points.is_empty()).then(|| points.len() - 1);
    Series { total_usd, points, highlight, parts: Vec::new(), models: Vec::new() }
}

/// Each point of `range` split by model, from `(day, model, usd)` rows, the biggest spender first (the bars' stacks).
pub fn parts(range: Range, today: jiff::civil::Date, rows: &[(String, String, f64)]) -> Vec<Vec<(SharedString, f64)>> {
    let keys: Vec<String> = range_days(range, today).into_iter().map(|d| d.to_string()).collect();
    keys.iter()
        .map(|k| {
            let mut by: Vec<(SharedString, f64)> = Vec::new();
            for (_, model, usd) in rows.iter().filter(|r| r.0 == *k) {
                let Some(name) = usage_model(model) else { continue };
                match by.iter_mut().find(|p| p.0 == name) {
                    Some(p) => p.1 += usd,
                    None => by.push((name, *usd)),
                }
            }
            nova_data::sequence_core::sort::by(&mut by, &|a, b| b.1.total_cmp(&a.1));
            by
        })
        .collect()
}

/// Spend per local day and model, `(day "YYYY-MM-DD", model id, usd)`.
pub fn daily_by_model(events: &[seq_usage::UsageEvent], tz: &jiff::tz::TimeZone) -> Vec<(String, String, f64)> {
    let mut rows: std::collections::BTreeMap<(String, String), f64> = Default::default();
    for e in events.iter().filter(|e| !e.model.is_empty()) {
        let (Some(c), Ok(t)) = (e.cost_usd, jiff::Timestamp::from_millisecond(e.ts)) else { continue };
        *rows.entry((t.to_zoned(tz.clone()).date().to_string(), e.model.clone())).or_default() += c;
    }
    rows.into_iter().map(|((d, m), v)| (d, m, v)).collect()
}

/// By model for one range (T82): `events` on the range's calendar days in `tz`, the days its bars draw (a
/// rolling window of hours counted part of a day no bar shows, so the rows did not add up to
/// the bars).
pub fn range_models(range: Range, today: jiff::civil::Date, tz: &jiff::tz::TimeZone, events: &[seq_usage::UsageEvent]) -> Vec<ModelUsage> {
    let first = range_days(range, today).first().copied().unwrap_or(today);
    let inside: Vec<seq_usage::UsageEvent> =
        events.iter().filter(|e| jiff::Timestamp::from_millisecond(e.ts).is_ok_and(|t| (first..=today).contains(&t.to_zoned(tz.clone()).date()))).cloned().collect();
    by_model(&inside)
}

/// Runs, tokens and spend per model over the last 30 days, the most spent first.
pub fn by_model(events: &[seq_usage::UsageEvent]) -> Vec<ModelUsage> {
    // Grouped by the name Usage shows, so two ids of one model are one row and a placeholder is none.
    let mut rows: Vec<(SharedString, std::collections::HashSet<&str>, u64, f64, bool)> = Vec::new();
    for e in events.iter() {
        let Some(name) = usage_model(&e.model) else { continue };
        let i = match rows.iter().position(|r| r.0 == name) {
            Some(i) => i,
            None => {
                rows.push((name, Default::default(), 0, 0.0, false));
                rows.len() - 1
            }
        };
        let r = &mut rows[i];
        r.1.insert(e.session_id.as_str());
        r.2 += e.tokens();
        r.3 += e.cost_usd.unwrap_or(0.0);
        r.4 |= e.cost_usd.is_some();
    }
    // The most tokens first: Usage shows no cost (cost is not relevant
    // to the person).
    nova_data::sequence_core::sort::by(&mut rows, &|a, b| b.2.cmp(&a.2).then(b.3.total_cmp(&a.3)));
    // Every other model folds last, whatever it spent.
    if let Some(i) = rows.iter().position(|r| r.0.as_ref() == super::usage::OTHER) {
        let other = rows.remove(i);
        rows.push(other);
    }
    rows.into_iter().map(|(m, sessions, tokens, usd, priced)| ModelUsage { model: m, runs: sessions.len() as u32, tokens, spend_usd: usd, priced }).collect()
}

/// Spend per local day, `(day "YYYY-MM-DD", usd)`, from the usage store's events (priced as `Usage::spend` prices
/// them, so the bars, the model table and Spend today agree).
pub fn daily(events: &[seq_usage::UsageEvent], tz: &jiff::tz::TimeZone) -> Vec<(String, f64)> {
    let mut days: std::collections::BTreeMap<String, f64> = Default::default();
    for e in events {
        let (Some(c), Ok(t)) = (e.cost_usd, jiff::Timestamp::from_millisecond(e.ts)) else { continue };
        *days.entry(t.to_zoned(tz.clone()).date().to_string()).or_default() += c;
    }
    days.into_iter().collect()
}

fn no_series() -> Vec<Series> {
    Range::ALL.iter().map(|_| Series { total_usd: 0.0, points: Vec::new(), highlight: None, parts: Vec::new(), models: Vec::new() }).collect()
}

type UsageData = (Vec<Series>, Vec<ModelUsage>);

/// The Usage view as read last, by `usage.db`'s stamp and the local day.
type UsageKept = nova_data::Kept<(nova_data::Stamp, jiff::civil::Date), UsageData>;

/// The kept Usage view of the store in `data`, one per data folder. One shared slot let any other store's read (another
/// test in the same process, a second profile) evict this one's, so a reopened view read again in front of the person
/// instead of showing what it had (the flake in `the_usage_view_opens_on_what_was_read_and_catches_up_behind`).
pub fn usage_kept(data: &std::path::Path) -> &'static UsageKept {
    static ALL: std::sync::OnceLock<std::sync::Mutex<Vec<(std::path::PathBuf, &'static UsageKept)>>> = std::sync::OnceLock::new();
    let mut all = ALL.get_or_init(Default::default).lock().unwrap();
    if let Some((_, k)) = all.iter().find(|(p, _)| p == data) {
        return k;
    }
    // Leaked once per data folder (one in the app); `Kept::warm` reads into it from a background thread.
    let k: &'static UsageKept = Box::leak(Box::new(UsageKept::new()));
    all.push((data.to_path_buf(), k));
    k
}

fn usage_version(b: &Back, now: i64) -> (nova_data::Stamp, jiff::civil::Date) {
    let day = jiff::Timestamp::from_millisecond(now).map(|t| t.to_zoned(jiff::tz::TimeZone::system()).date()).unwrap_or_default();
    (nova_data::usage_stamp(&b.data), day)
}

/// Usage for the three ranges (the last 7 days, 30 days and 12 months) and the model table (the last 30 days), or
/// nothing when `usage.db` cannot be read or holds no spend. A year of a busy person's events takes a few hundred ms to
/// read, so the view is kept by the file's stamp (and read ahead, [`warm_usage`]).
pub fn usage(b: &Back, now: i64) -> UsageData {
    usage_kept(&b.data).get(&b.data, usage_version(b, now), || read_usage(b, now))
}

/// Reads the Usage view ahead, in the background.
pub fn warm_usage(b: &Back, now: i64) {
    let back = b.clone();
    usage_kept(&b.data).warm(&b.data, usage_version(b, now), move || read_usage(&back, now))
}

fn read_usage(b: &Back, now: i64) -> UsageData {
    // The usage set's accounts only, as Limits reads them: a row under an id no account holds counts nowhere.
    let Ok(events) = b.api.usage_events(now - 92 * 86_400_000) else { return (no_series(), Vec::new()) };
    let tz = jiff::tz::TimeZone::system();
    let today = jiff::Timestamp::from_millisecond(now).map(|t| t.to_zoned(tz.clone()).date()).unwrap_or_default();
    let days = daily(&events, &tz);
    let split = daily_by_model(&events, &tz);
    let series = if days.iter().any(|d| d.1 > 0.0) {
        Range::ALL.iter().map(|r| Series { parts: parts(*r, today, &split), models: range_models(*r, today, &tz, &events), ..series(*r, today, &days) }).collect()
    } else {
        no_series()
    };
    let month = range_models(Range::Month, today, &tz, &events);
    (series, month)
}

fn show_usage((series, models): UsageData, cx: &mut App) {
    // Home's state exists once Home has opened; until then Home reads all of this itself when it opens.
    if !cx.has_global::<HomeState>() {
        return;
    }
    let s = cx.global_mut::<HomeState>();
    s.series = series;
    s.by_model = models;
    s.usage_loaded = true;
}

/// 777: reads the accounts and their plan limits (the accounts store and `usage.db`) in the background and keeps them in
/// HomeState; the view draws that copy, so a redraw (a chip's hover) reads nothing.
fn reload_plans(b: &Back, cx: &mut App) {
    let inputs = usage_corner::plan_inputs(cx);
    let api = b.api.clone();
    let read = cx.background_executor().spawn(async move { (usage_corner::read_entries(&api, inputs), api.account_limits().unwrap_or_default()) });
    cx.spawn(async move |cx| {
        let (plans, limits) = read.await;
        cx.update(|cx| {
            if !cx.has_global::<HomeState>() {
                return;
            }
            let s = cx.global_mut::<HomeState>();
            s.plans = plans;
            s.limits = limits;
            cx.refresh_windows();
        })
    })
    .detach();
}

/// The plan limits changed (`usage://limits`, a limits probe is done): read them again, in the background.
pub fn plans_changed(cx: &mut App) {
    // Before Home has opened there is no copy to refresh: Home reads the plans when it opens (the
    // usage corner's Use crashed 0.2.1 on Windows with "no state of type ...HomeState exists").
    if !cx.has_global::<HomeState>() {
        return;
    }
    if let Some(b) = backend::back(cx) {
        reload_plans(&b, cx);
    }
}

/// Reads the usage store for the Usage view (on opening it; other changes leave it as read). After new usage the view
/// read before shows at once and the new one replaces it when its read, in the background, is done.
pub fn reload_usage(cx: &mut App) {
    // The limits are asked for again as Usage opens; `usage://limits` re-reads the plans when they are in.
    nova_data::limits_probe(cx);
    reread_usage(cx);
}

/// [`reload_usage`] without asking for the limits (the refresh asks for them itself and waits).
pub fn reread_usage(cx: &mut App) {
    let Some(b) = backend::back(cx) else { return };
    reload_plans(&b, cx);
    let now = nova_data::now_ms();
    let ver = usage_version(&b, now);
    let kept = usage_kept(&b.data);
    match kept.kept(&b.data, &ver) {
        Some((d, true, _)) => show_usage(d, cx),
        Some((d, false, _)) => {
            show_usage(d, cx);
            let read = cx.background_executor().spawn(async move {
                let started = std::time::Instant::now();
                let d = read_usage(&b, now);
                kept.keep(&b.data, ver, d.clone(), started);
                d
            });
            cx.spawn(async move |cx| {
                let d = read.await;
                cx.update(|cx| {
                    show_usage(d, cx);
                    cx.refresh_windows();
                })
            })
            .detach();
        }
        None => show_usage(usage(&b, now), cx),
    }
}

/// Everything Home shows, from the store. `with_usage` also reads `usage.db` (the Usage view).
pub fn load(b: &Back, with_usage: bool) -> Result<HomeState, String> {
    let roster = b.api.teammates_list(None).unwrap_or_default();
    let o = b.api.home_overview().map_err(|e| backend::say(&e))?;
    let history = b.api.waiting_history(20).map_err(|e| backend::say(&e))?;
    let mut s = HomeState { real: true, ..HomeState::default() };
    s.overview = overview(&o);
    s.pilots = pilots(&o, &roster);
    s.sandboxes = sandboxes(&b.api.sandboxes_list().map_err(|e| backend::say(&e))?);
    // A linked computer's question first: its run holds it 10 minutes, then denies it.
    s.waiting = b.api.device_questions().iter().map(|q| device_wait(q, asked_in(b, q.thread_id), &roster, o.now)).collect();
    // Then a friend's workspace invite: Join is one press from Home.
    let asks = b.api.ws_invites().map(|v| crate::pages::settings::people::ws_asks_in(&v)).unwrap_or_default();
    s.waiting.extend(ws_waits(&asks));
    s.waiting.extend(o.waiting.iter().cloned().map(|w| wait_item(w, &b.api, &roster, o.now)));
    s.asked = history.into_iter().map(|a| asked(a, &roster)).collect();
    s.overview_waiting = 2;
    s.docs = docs(&b.api.docs_list("recent", None).map_err(|e| backend::say(&e))?, &roster, o.now);
    // The cap: off, the $500 a month preset, or a custom amount (a day cap reads "a day").
    let cap = &o.cap.cap;
    s.cap_day = matches!(serde_period(&o.cap), Some("day"));
    match cap.usd {
        None => s.cap = Cap::Off,
        Some(v) if (v - CAP_PRESET as f64).abs() < 1e-9 && !s.cap_day => s.cap = Cap::Preset,
        Some(v) => {
            s.cap = Cap::Custom;
            s.custom_cap = v as f32;
        }
    }
    control(b, &mut s);
    s.paused = !o.pilots.is_empty() && o.pilots.iter().all(|c| c.status.state == PilotState::Paused);
    if with_usage {
        let (series, models) = usage(b, o.now);
        s.series = series;
        s.by_model = models;
    } else {
        s.series = no_series();
        s.by_model = Vec::new();
    }
    s.plans = Vec::new();
    s.usage_loaded = with_usage;
    Ok(s)
}

fn serde_period(c: &nova_data::sequence_core::limits::CapState) -> Option<&'static str> {
    match nova_data::serde_json::to_value(c).ok()?.get("period")?.as_str()? {
        "day" => Some("day"),
        _ => Some("month"),
    }
}

/// Guardrails, permissions and the runtime selects from the store.
fn control(b: &Back, s: &mut HomeState) {
    if let Ok(g) = b.call("guardrails_get", json!({})) {
        let on: Vec<&str> = g["ask_before"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        for (i, w) in GUARD_WORDS.iter().enumerate() {
            s.guardrails[i] = on.contains(w);
        }
    }
    if let Ok(r) = b.call("runtime_settings_get", json!({})) {
        s.picks[pick_of("parallel")] = at_or_below(&PARALLEL, r["parallel_runs"].as_u64().unwrap_or(3));
        s.picks[pick_of("timeout")] = at_or_below(&TIMEOUTS, r["run_timeout_min"].as_u64().unwrap_or(45));
        s.picks[pick_of("retry")] = r["retry_failed"].as_u64().unwrap_or(1).min(2) as usize;
        s.picks[pick_of("internet")] = INTERNET.iter().position(|w| r["internet"] == *w).unwrap_or(0);
    }
    if let Ok(d) = b.api.pilot_defaults_get() {
        let p = nova_data::serde_json::to_value(d.permission).ok();
        let word = p.as_ref().and_then(|p| p.as_str());
        s.picks[pick_of("permissions")] = word
            .and_then(|word| crate::pages::settings::data::PILOT_PERMISSIONS.iter().position(|(w, _)| *w == word))
            .unwrap_or(crate::pages::settings::data::PILOT_PERMISSIONS.len() - 1);
    }
}

/// A control setting the person changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Cap,
    Guardrails,
    Pick(&'static str),
    Paused,
}

/// Writes one control setting from `s` to the store.
pub fn save(b: &Back, s: &HomeState, what: Setting) -> Result<(), String> {
    let r = match what {
        Setting::Cap => {
            let usd = match s.cap {
                Cap::Off => Value::Null,
                Cap::Preset => json!(CAP_PRESET),
                Cap::Custom => json!(s.custom_cap),
            };
            let period = if s.cap_day && s.cap == Cap::Custom { "day" } else { "month" };
            b.call("spend_cap_set", json!({ "usd": usd, "period": period })).map(drop)
        }
        Setting::Guardrails => {
            let on: Vec<&str> = GUARD_WORDS.iter().zip(s.guardrails).filter(|(_, on)| *on).map(|(w, _)| *w).collect();
            b.call("guardrails_set", json!({ "ask_before": on })).map(drop)
        }
        Setting::Pick("permissions") => {
            let mut d = b.api.pilot_defaults_get().map_err(|e| e.message)?;
            let word = crate::pages::settings::data::PILOT_PERMISSIONS[s.picks[pick_of("permissions")]].0;
            d.permission = nova_data::serde_json::from_value(json!(word)).ok();
            return b.api.pilot_defaults_set(&d).map(drop).map_err(|e| e.message);
        }
        Setting::Pick(menu @ ("parallel" | "timeout" | "retry" | "internet")) => {
            let k = s.picks[pick_of(menu)];
            let patch = match menu {
                "parallel" => json!({ "parallel_runs": PARALLEL[k] }),
                "timeout" => json!({ "run_timeout_min": TIMEOUTS[k] }),
                "retry" => json!({ "retry_failed": k }),
                _ => json!({ "internet": INTERNET[k] }),
            };
            b.call("runtime_settings_set", patch).map(drop)
        }
        // The mode select and the docs filters are this window's alone.
        Setting::Pick(_) => return Ok(()),
        Setting::Paused => return b.api.pilots_pause_all(s.paused).map(drop).map_err(|e| e.message),
    };
    r.map_err(|e| backend::say(&e))
}

/// Reads Home again, keeping what the person is looking at (view, range, menus, disclosure).
pub fn reload(cx: &mut App) {
    let Some(b) = backend::back(cx) else { return };
    let Some(old) = cx.try_global::<HomeState>().cloned() else { return };
    match load(&b, false) {
        Ok(mut s) => {
            // The usage store is read when the Usage view opens, not on every change.
            s.series = old.series;
            s.by_model = old.by_model;
            s.plans = old.plans;
            s.limits = old.limits;
            s.usage_loaded = old.usage_loaded;
            s.usage_view = old.usage_view;
            s.tab = old.tab;
            s.range = old.range;
            s.open_menu = old.open_menu;
            s.editing_guardrails = old.editing_guardrails;
            s.advanced = old.advanced;
            s.sort = old.sort;
            s.picks[pick_of("mode")] = old.picks[pick_of("mode")];
            s.picks[pick_of("docs-chat")] = old.picks[pick_of("docs-chat")];
            cx.set_global(s);
        }
        Err(e) => fail(e, cx),
    }
}

/// The first read, and the subscription that keeps Home live.
pub fn start(b: &Back, cx: &mut App) -> HomeState {
    backend::listen(Area::Home, reload, cx);
    // The usage views read a month or a year of events: read them ahead, so opening them does not wait.
    warm_usage(b, nova_data::now_ms());
    crate::pages::settings::real::warm_usage(&b.data);
    load(b, false).unwrap_or_else(|e| {
        fail(e, cx);
        HomeState { real: true, ..HomeState::empty() }
    })
}

/// Where an action leads after it ran.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    Stay,
    Go(Route),
    Ticket(i64),
    Automation(String),
}

/// Acts on a waiting item through the store (`waiting_act`): the store's own steps run there; the rest go to the
/// handler its route names (an approval, a routine question, a merge, or opening the place).
/// A merge runs in the background and says how it went in a toast.
pub fn perform(b: &Back, item: &str, action: &str, cx: &mut App) -> Result<Next, String> {
    // A linked computer's question answers only through its link, only while listed; only the exact `allow` is a Yes
    // and `deny` a No (review F5).
    if item.starts_with("device:") {
        let q = b.api.device_questions().into_iter().find(|q| device_item(q) == item).ok_or(QUESTION_GONE)?;
        let allow = match action {
            "allow" => true,
            "deny" => false,
            other => return Err(format!("This app cannot do {other} yet.")),
        };
        // The kit's skip covers this wall-clock guard too, so a test skips both (`skip_ahead`, zero in the app).
        let now = nova_data::now_ms() + nova_kit::motion::skipped().as_millis() as i64;
        if allow && now - q.since < FRESH_MS {
            return Err(JUST_ARRIVED.into());
        }
        return b.api.device_question_answer(&q.chat_id, &q.run, &q.id, allow).map(|()| Next::Stay);
    }
    // A friend's workspace invite is answered as People and the inbox answer it, and the inbox forgets it.
    if let Some(invite) = item.strip_prefix("ws:") {
        let yes = match action {
            "join" => true,
            "decline" => false,
            other => return Err(format!("This app cannot do {other} yet.")),
        };
        let done = crate::pages::settings::people::ws_reply(&b.api, invite, yes, cx);
        crate::pages::settings::people::publish_requests(cx);
        return done.map(|()| Next::Stay);
    }
    let acted = b.call("waiting_act", json!({ "id": item, "action": action })).map_err(|e| backend::say(&e))?;
    if acted["done"] == true {
        return Ok(Next::Stay);
    }
    let (cmd, args) = (acted["route"]["command"].as_str().unwrap_or(""), &acted["route"]["args"]);
    let n = |k: &str| args[k].as_i64();
    match cmd {
        "respond_approval" => {
            let d = if args["decision"] == "allow" { Decision::Allow } else { Decision::Deny };
            let id = args["approval_id"].as_str().unwrap_or_default().to_string();
            if b.api.respond_approval(id, d) {
                Ok(Next::Stay)
            } else {
                Err("That question is no longer open: its run ended.".into())
            }
        }
        "routine_approval_answer" => b.api.routine_approval_answer(n("id").unwrap_or(0), args["allow"] == true).map(|_| Next::Stay),
        "worktree_merge" => {
            let (api, tid) = (b.api.clone(), n("thread_id").unwrap_or(0));
            let job = nova_data::seq_shell::rt::spawn(async move { api.worktree_merge(tid).await });
            cx.spawn(async move |cx| {
                let r = job.await.map_err(|e| e.to_string()).and_then(|r| r);
                cx.update(|cx| {
                    match r {
                        Ok(_) => nova_kit::overlays::toast(nova_kit::overlays::Toast::done("Merged"), cx),
                        Err(e) => fail(e, cx),
                    }
                    reload(cx);
                    cx.refresh_windows();
                })
            })
            .detach();
            Ok(Next::Stay)
        }
        "worktree_diff" => Ok(match n("thread_id") {
            Some(t) => Next::Go(crate::pages::surfaces::real_route(t, &crate::pages::surfaces::Open::Changes)),
            None => Next::Stay,
        }),
        "open" => Ok(if let Some(t) = n("ticket_id") {
            Next::Ticket(t)
        } else if let Some(t) = n("thread_id") {
            Next::Go(crate::real::route_of(&b.api, t))
        } else if let Some(a) = args["automation_id"].as_str() {
            Next::Automation(a.to_string())
        } else {
            Next::Stay
        }),
        other => Err(format!("This app cannot do {other} yet.")),
    }
}

/// [`perform`], then Home reads the store again and the window goes where the action leads.
pub fn act(b: &Back, item: &str, action: &str, window: &mut Window, cx: &mut App) {
    let next = perform(b, item, action, cx);
    reload(cx);
    window.refresh();
    match next {
        Ok(Next::Stay) => {}
        Ok(Next::Go(r)) => super::ui::go(r, window, cx),
        Ok(Next::Ticket(t)) => crate::pages::factory::open(t, window, cx),
        Ok(Next::Automation(a)) => crate::pages::automations::go(&format!("detail/{a}"), window, cx),
        Err(e) => fail(e, cx),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::home::GUARDRAILS;

    /// A friend's workspace invite waits on Home only while it waits for this person's answer: the ask in People's
    /// words, the friend's face, Decline then Join (Join the main one), the shared-workspace notice as its detail.
    /// One joining or withdrawn waits on nobody.
    #[test]
    fn a_pending_workspace_invite_waits_on_home_with_decline_and_join() {
        use crate::pages::settings::people::WsAsk;
        use nova_data::seq_shell::peers::ws_invites::{ws_sentence, WS_SHARED_NOTICE};
        let ask = |id: &str, state: &str| WsAsk { id: id.into(), from: "ana".into(), friend: "Ana Ruiz".into(), workspace: "Studio".into(), role: "admin".into(), state: state.into() };
        let rows = ws_waits(&[ask("w1", "pending"), ask("w2", "joining"), ask("w3", "withdrawn")]);
        assert_eq!(rows.len(), 1, "only the one waiting for an answer");
        let w = &rows[0];
        assert_eq!(w.id.as_ref(), "ws:w1");
        assert_eq!(w.title.to_string(), ws_sentence("pending", "Ana Ruiz", "Studio", "admin"));
        assert_eq!(w.pilot.name().as_ref(), "Ana Ruiz");
        assert_eq!(w.at.as_ref(), WS_SHARED_NOTICE, "the notice is the row's second line");
        let acts: Vec<(&str, &str, bool)> = w.actions.iter().map(|a| (a.id.as_ref(), a.label.as_ref(), a.primary)).collect();
        assert_eq!(acts, [("decline", "Decline", false), ("join", "Join", true)]);
    }

    #[test]
    fn series_fill_every_day_and_end_today() {
        let today = jiff::civil::date(2026, 11, 5);
        let daily = vec![("2026-11-05".to_string(), 2.0), ("2026-11-03".to_string(), 1.5), ("2026-10-02".to_string(), 4.0)];
        let w = series(Range::Week, today, &daily);
        assert_eq!(w.points.len(), 7);
        assert_eq!(w.points[6], ("Thu".into(), 2.0), "today is last and highlighted");
        assert_eq!(w.points[4].1, 1.5);
        assert_eq!(w.highlight, Some(6));
        assert!((w.total_usd - 3.5).abs() < 1e-9);
        let m = series(Range::Month, today, &daily);
        assert_eq!(m.points.len(), 30);
        // Contract change (7 days, 30 days, 90 days; was twelve month bars).
        let q = series(Range::Quarter, today, &daily);
        assert_eq!(q.points.len(), 90);
        assert_eq!(q.points[89], ("5".into(), 2.0), "today last");
        assert!((q.total_usd - 7.5).abs() < 1e-9, "the 34-day-old spend is inside 90 days");
    }

    /// By model counts the days the bars draw. A run late on the eighth day back
    /// is under seven days of hours but on no bar of the week, so the week's rows leave it out and add up to its bars.
    #[test]
    fn by_model_counts_the_days_the_bars_draw() {
        let tz = jiff::tz::TimeZone::UTC;
        let ev = |at: &str, usd: f64| seq_usage::UsageEvent {
            provider: "cursor".into(),
            account_id: "a".into(),
            session_id: at.into(),
            project: String::new(),
            model: "composer-2".into(),
            ts: at.parse::<jiff::Timestamp>().unwrap().as_millisecond(),
            input: 100,
            output: 10,
            cache_write: 0,
            cache_read: 0,
            reasoning: 0,
            cost_usd: Some(usd),
            cost_source: seq_usage::CostSource::Estimate,
            dedupe_key: at.into(),
            sidechain: false,
            agent_id: String::new(),
            source: seq_usage::Source::Log,
            request_id: String::new(),
            task_class: Default::default(),
        };
        let today = jiff::civil::date(2026, 11, 5);
        let events = vec![ev("2026-11-05T09:00:00Z", 2.0), ev("2026-10-29T23:00:00Z", 5.0)];
        let bars = series(Range::Week, today, &daily(&events, &tz));
        let rows = range_models(Range::Week, today, &tz, &events);
        let spent: f64 = rows.iter().map(|m| m.spend_usd).sum();
        assert!((spent - bars.total_usd).abs() < 1e-9, "the rows add up to the bars: {spent} vs {}", bars.total_usd);
        assert!((spent - 2.0).abs() < 1e-9);
    }

    /// Contract change (cost is not relevant to the person; was: an unpriced model reads "Price unknown" and the
    /// most spent comes first). By model lists the
    /// most tokens first, and a model with no published price (Antigravity's Gemini models) keeps its row and its
    /// tokens.
    #[test]
    fn by_model_lists_the_most_tokens_first_priced_or_not() {
        let ev = |model: &str, cost: Option<f64>| seq_usage::UsageEvent {
            provider: "antigravity".into(),
            account_id: "a".into(),
            session_id: "s".into(),
            project: String::new(),
            model: model.into(),
            ts: 0,
            input: 100,
            output: 10,
            cache_write: 0,
            cache_read: 0,
            reasoning: 0,
            cost_usd: cost,
            cost_source: if cost.is_some() { seq_usage::CostSource::Estimate } else { seq_usage::CostSource::Unpriced },
            dedupe_key: format!("{model}-{cost:?}"),
            sidechain: false,
            agent_id: String::new(),
            source: seq_usage::Source::Log,
            request_id: String::new(),
            task_class: Default::default(),
        };
        let rows = by_model(&[ev("claude-sonnet-4-5", Some(0.25)), ev("gemini-4-neon", None), ev("gemini-4-neon", None)]);
        let order: Vec<(String, u64)> = rows.iter().map(|m| (m.model.to_string(), m.tokens)).collect();
        assert_eq!(order.len(), 2, "{order:?}");
        assert!(order[0].1 > order[1].1 && !rows[0].priced && rows[1].priced, "the unpriced model, with more tokens, first: {order:?}");
    }

    /// The legend and By model listed raw ids beside model names ("claude-opus-5" by "Opus 5.5",
    /// "<synthetic>", "codex-auto-review"). The ids from that shot, each as Usage names it: no raw id, no placeholder,
    /// a harness's own pass folded into Other and listed last; two ids of one model are one row.
    #[test]
    fn usage_names_models_never_raw_ids() {
        use super::super::backend::usage_model;
        let name = |id: &str| usage_model(id).map(|s| s.to_string());
        for (id, want) in [
            ("claude-opus-5", "Opus 5"),
            ("claude-fable-5", "Fable 5"),
            ("claude-fable-5-2", "Fable 5.2"),
            ("claude-opus-4-8", "Opus 4.8"),
            ("claude-sonnet-5", "Sonnet 5"),
            ("claude-haiku-4-5-20251001", "Haiku 4.5"),
            ("gpt-6.1-terra", "GPT-6.1 Terra"),
            ("gpt-6-sol", "GPT-6 Sol"),
            ("gpt-5.5", "GPT-5.5"),
            ("codex-auto-review", super::super::usage::OTHER),
        ] {
            assert_eq!(name(id).as_deref(), Some(want), "{id}");
        }
        assert_eq!(name("<synthetic>"), None, "a placeholder is no model");
        assert_eq!(name("claude-sonnet-5-5"), Some(model_name("claude-sonnet-5-5").to_string()), "a catalogue model keeps its name");
        let ev = |model: &str, session: &str, cost: f64| seq_usage::UsageEvent {
            provider: "claude".into(),
            account_id: "a".into(),
            session_id: session.into(),
            project: String::new(),
            model: model.into(),
            ts: 0,
            input: 100,
            output: 10,
            cache_write: 0,
            cache_read: 0,
            reasoning: 0,
            cost_usd: Some(cost),
            cost_source: seq_usage::CostSource::Estimate,
            dedupe_key: format!("{model}-{session}"),
            sidechain: false,
            agent_id: String::new(),
            source: seq_usage::Source::Log,
            request_id: String::new(),
            task_class: Default::default(),
        };
        let rows = by_model(&[
            ev("codex-auto-review", "s1", 9.0),
            ev("<synthetic>", "s2", 0.0),
            ev("claude-haiku-4-5-20251001", "s3", 1.0),
            ev("claude-haiku-4-5", "s4", 2.0),
            ev("claude-opus-5", "s5", 5.0),
        ]);
        let names: Vec<&str> = rows.iter().map(|m| m.model.as_ref()).collect();
        // Contract change (cost is not relevant to the person; was the most spent first, Opus then Haiku): the most
        // tokens first, so Haiku's two runs lead.
        assert_eq!(names, ["Haiku 4.5", "Opus 5", super::super::usage::OTHER], "one row per name, Other last, no placeholder");
        assert_eq!((rows[0].runs, rows[0].tokens), (2, 2 * rows[1].tokens), "the two Haiku ids are one row");
    }

    #[test]
    fn selects_read_the_nearest_stored_value() {
        assert_eq!(at_or_below(&PARALLEL, 5), 3, "5 parallel runs shows as 4");
        assert_eq!(at_or_below(&TIMEOUTS, 45), 2);
        assert_eq!(at_or_below(&TIMEOUTS, 1440), 4);
        assert_eq!(SELECTS[pick_of("internet")].1[INTERNET.iter().position(|w| *w == "approved").unwrap()], "Approved sites only");
        assert_eq!(GUARDRAILS.len(), GUARD_WORDS.len());
    }

    /// 636: a linked computer's question is one Needs you row: its words as they arrived, where the person asked and
    /// how long, Deny then Allow as core gives a local approval, Allow the only primary, and nothing more.
    #[test]
    fn a_device_question_is_one_needs_you_row() {
        let q = DeviceQuestion {
            chat_id: "dev-c2".into(),
            run: "r1".into(),
            id: "ap1".into(),
            label: "Use notepad.exe on Home PC?".into(),
            key: "ab".repeat(32),
            name: "Home PC".into(),
            thread_id: Some(7),
            since: 0,
        };
        let w = device_wait(&q, Some("site-launch".into()), &[], 60_000);
        let words = nova_data::sequence_core::proof::sha256_hex(b"Use notepad.exe on Home PC?");
        assert_eq!(w.id.as_ref(), format!("device:dev-c2:r1:ap1:0:{words}"));
        // Review N5: the same id asked with other words, or asked again later, is another row.
        let other = DeviceQuestion { label: "Use cmd.exe on Home PC?".into(), ..q.clone() };
        let later = DeviceQuestion { since: 1, ..q.clone() };
        assert_ne!(device_item(&other), device_item(&q), "other words");
        assert_ne!(device_item(&later), device_item(&q), "asked again later");
        assert_eq!(w.kind, WaitKind::Approval);
        assert_eq!(w.title.as_ref(), "Use notepad.exe on Home PC?");
        assert_eq!(w.at.as_ref(), "site-launch, waiting 1m");
        let ids: Vec<&str> = w.actions.iter().map(|a| a.id.as_ref()).collect();
        assert_eq!(ids, ["deny", "allow"]);
        let labels: Vec<&str> = w.actions.iter().map(|a| a.label.as_ref()).collect();
        assert_eq!(labels, ["Deny", "Allow"]);
        let primary: Vec<&str> = w.actions.iter().filter(|a| a.primary).map(|a| a.id.as_ref()).collect();
        assert_eq!(primary, ["allow"]);
        assert!(w.hint.is_none() && w.body.is_none());
        assert_eq!(w.pilot.name(), "Home PC", "no Pilot made for that computer: its name");
        for place in [None, Some(String::new())] {
            assert_eq!(device_wait(&q, place, &[], 0).at.as_ref(), "Home PC, waiting now", "no chat: the computer");
        }
        let mate: Teammate = nova_data::serde_json::from_value(json!({ "id": "pc", "name": "Scout", "agent": "claude", "device": { "key": q.key, "name": "Home PC" } })).unwrap();
        assert_eq!(device_wait(&q, None, &[mate], 0).pilot.name(), "Scout", "the Pilot made for that computer asks");
    }
}
