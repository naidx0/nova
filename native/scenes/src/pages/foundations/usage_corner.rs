//! The footer's Usage popover (B13, owner: "click bottom left and you can see whichever accounts you have attached
//! and how much you have left, so it's very clear in terms of subscriptions, not spend"). Max, Nov 30 ("its not clear
//! and for multiple providers"): one row per signed-in provider, "No limit reported" for a provider with none, and "See
//! usage" at the foot. Max, Nov 30 00:41: each window one row of its label, a 6 px bar, the percent alone and a reset
//! countdown; a refresh at the head.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::Button;
use nova_kit::overlays::place::{Align, Placement, Rect, Side};
use nova_kit::overlays::{self, Overlay};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{radius, sp_2};
use nova_kit::{u, ActiveTheme};
use nova_shell::Route;

use crate::pages::home::limits::{AccountLimits, LimitWindow};
use crate::pages::home::{self, Tab};
use crate::pages::settings::providers;

// Heights and paddings by role (#1029), one name per place a design fixes a size.
// Owner, Nov 17 walk (T3's usage view): the meter is a real bar, the percent is the row's biggest number.
const METER_H: f32 = 8.;
const USAGE_ROW_PAD_Y: f32 = 12.;
const USAGE_ROW_GAP: f32 = 10.;
#[cfg(test)]
const CORNER_PAD_X: f32 = 14.;
const CORNER_PAD_Y: f32 = 8.;
// The popover's compact rows (Max, Nov 27 walk, 06.png).
/// Details' quiet meter ([`quiet_bar`]).
const QUIET_METER_H: f32 = 4.;
/// The popover's window bars (Max, Nov 30 00:41: "make the actual bars... a little bit thicker"; were 4): round ends.
pub const POPOVER_BAR_H: f32 = 6.;
const POPOVER_ROW_PAD: f32 = 8.;
const POPOVER_ROW_GAP: f32 = 6.;
const POPOVER_LOGO: f32 = 16.;

pub const POPOVER: &str = "usage-corner";
/// Wide enough that a window's bar, its percent and its countdown share one line with a short label (Max, Nov 30 00:41).
const WIDTH: f32 = 368.0;

/// How much of an account's current window is left and when it resets. On real data it comes from
/// `Api::plan_limits()`; in the scenes, the sample accounts carry one. An account with none says what Nova counted today.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    pub left_pct: u8,
    /// `None` when the feed gave no reset time.
    pub resets_in_min: Option<u32>,
}

/// A plan limit as the popover shows it: percent left is 100 - used, rounded; the reset is relative to `now_ms`.
pub fn limit_from(used_pct: f64, resets_at_ms: Option<i64>, now_ms: i64) -> Limit {
    Limit {
        left_pct: (100.0 - used_pct).round().clamp(0.0, 100.0) as u8,
        resets_in_min: resets_at_ms.map(|r| ((r - now_ms).max(0) / 60_000) as u32),
    }
}

type Rows = Vec<nova_data::seq_shell::accounts::AccountPlanLimit>;

/// A stand-in `plan_limits` result for tests (the scenes' sample accounts have no Api to ask).
struct FakeLimits(Rows);
impl gpui::Global for FakeLimits {}

pub fn set_fake_limits(rows: Rows, cx: &mut App) {
    cx.set_global(FakeLimits(rows));
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Entry {
    pub id: String,
    pub logo: String,
    /// The provider's display name ("Claude", "Codex"): two accounts on different providers can share a name.
    pub provider: String,
    pub name: String,
    pub plan: String,
    pub limit: Option<Limit>,
    /// Why there is no limit, from the last limits probe (`Api::limits_probe`); `None`: never probed.
    pub why: Option<nova_data::seq_usage::ProbeReason>,
    /// When the number was read, for one older than the core's fresh span (`LimitState::AsOf`): the row says "as of".
    pub as_of: Option<i64>,
    /// Why the core shows no number (`LimitState::Unknown`): the row says it once, never 0%.
    pub unknown: Option<nova_data::seq_shell::accounts::NoNumber>,
    /// The account a new chat of its provider runs on.
    pub is_default: bool,
    /// Its provider has another account in the list: the row marks the default "In use" and offers "Use" on the others.
    pub switchable: bool,
    /// What Nova counted on it today, from its own usage rows: runs (sessions) and tokens. A row with no plan limit says
    /// this instead of "No limit data" (Max, Nov 27 walk, 02: Antigravity in use and "No limit data for Antigravity").
    pub runs: usize,
    pub tokens: u64,
}

/// The one-click switch's words (T3 Code's account switch): the default's mark and the others' button.
pub const IN_USE: &str = "In use";
pub const USE: &str = "Use";

/// The words before the names of the accounts with no limit and no run today.
pub const IDLE_LINE: &str = "No runs today on";

/// The one button an Antigravity row with its sign-in in the keychain shows.
pub const KEYCHAIN_BUTTON: &str = "Use my Antigravity sign-in";

/// What a row with no limit says in its reset's place: the probe's reason, in T3 Code's words (signed out, an API
/// key's plan has no limits, the ask failed), or that the provider reports none.
pub fn none_text(why: Option<nova_data::seq_usage::ProbeReason>) -> &'static str {
    use nova_data::seq_usage::ProbeReason;
    match why {
        Some(ProbeReason::SignedOut) => "Signed out",
        Some(ProbeReason::NoPlanLimits) => "API key, no plan limits",
        Some(ProbeReason::CustomEndpoint) => "Custom endpoint, no plan limits",
        Some(ProbeReason::Expired) => "Start an Antigravity turn to renew it",
        Some(ProbeReason::NeedsKeychain) => "Sign in with Google to see Antigravity limits",
        Some(ProbeReason::Failed) => "Could not read limits",
        Some(ProbeReason::Ok) | None => "No plan limits reported",
    }
}

/// What a row with no number says: the core's reason (`LimitState::Unknown`), else the probe's ([`none_text`]); where
/// neither says more than "no limit data" (a provider that reports none), what Nova counted today ([`today_text`]).
pub fn unknown_text(e: &Entry) -> String {
    use nova_data::seq_shell::accounts::NoNumber;
    use nova_data::seq_usage::ProbeReason;
    match e.unknown {
        Some(NoNumber::Probe(r)) if r != ProbeReason::Ok => none_text(Some(r)).into(),
        Some(NoNumber::Lapsed) => "Window reset, not read since".into(),
        Some(NoNumber::Stale) => "Last read over a day ago".into(),
        _ if !matches!(e.why, None | Some(ProbeReason::Ok)) => none_text(e.why).into(),
        _ => today_text(e),
    }
}

/// "3 runs, 48k tokens today", or "No runs today".
pub fn today_text(e: &Entry) -> String {
    if e.runs == 0 {
        return "No runs today".into();
    }
    format!("{} today", counted_text(e))
}

/// "3 runs, 48k tokens": what Nova counted, the footer row's words (walk 23:21: "no ellipsis on Cursor's line (shorter
/// words)"; the popover is today's).
pub fn counted_text(e: &Entry) -> String {
    let runs = if e.runs == 1 { "1 run".to_string() } else { format!("{} runs", e.runs) };
    let tokens = match e.tokens {
        n if n >= 999_500 => format!("{:.1}M", n as f64 / 1_000_000.0),
        n if n >= 1_000 => format!("{:.0}k", n as f64 / 1_000.0),
        n => n.to_string(),
    };
    format!("{runs}, {tokens} tokens")
}

/// Counts today's runs and tokens on each entry from Nova's own usage rows (no token or credential file is read).
fn with_today(api: &nova_data::Api, mut list: Vec<Entry>) -> Vec<Entry> {
    let tz = nova_data::jiff::tz::TimeZone::system();
    let Some(since) = nova_data::jiff::Timestamp::now().to_zoned(tz).start_of_day().ok().map(|z| z.timestamp().as_millisecond()) else { return list };
    let events = api.usage_events(since).unwrap_or_default();
    for e in &mut list {
        let mine: Vec<_> = events.iter().filter(|u| u.account_id == e.id).collect();
        e.runs = mine.iter().map(|u| u.session_id.as_str()).collect::<std::collections::BTreeSet<_>>().len();
        e.tokens = mine.iter().map(|u| u.tokens()).sum();
    }
    list
}

/// "as of 2h ago" for a number read before the core's fresh span; `None` for a fresh one.
pub fn as_of_text(e: &Entry, now_ms: i64) -> Option<String> {
    Some(as_of_words(e.as_of?, now_ms))
}

/// "as of 2h ago": when a number read at `at_ms` was read.
fn as_of_words(at_ms: i64, now_ms: i64) -> String {
    let m = ((now_ms - at_ms).max(0) / 60_000) as u32;
    match m {
        0..=59 => format!("as of {m}m ago"),
        _ => format!("as of {}h ago", m / 60),
    }
}

pub fn left_text(l: Limit) -> String {
    format!("{}% left", l.left_pct)
}

pub fn reset_text(l: Limit) -> String {
    let Some(m) = l.resets_in_min else { return "resets soon".into() };
    match m {
        0..=4 => "resets soon".into(),
        5..=59 => format!("resets in {m}m"),
        60..=2879 => format!("resets in {}h", m / 60),
        _ => format!("resets in {}d", m / 1440),
    }
}

fn sample_limit(account_id: &str) -> Option<Limit> {
    match account_id {
        "acc_claude_work" => Some(Limit { left_pct: 62, resets_in_min: Some(180) }),
        "acc_codex_personal" => Some(Limit { left_pct: 38, resets_in_min: Some(2 * 1440) }),
        _ => None,
    }
}

/// The scenes' sample counts for today: Cursor reports no plan limits and was used (Max's 02, with Antigravity).
fn sample_today(account_id: &str) -> (usize, u64) {
    match account_id {
        "acc_cursor_personal" => (4, 61_400),
        _ => (0, 0),
    }
}

thread_local! {
    static CORNER_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many reads of the store the popover has started on this thread (tests: once on opening, never as it draws).
pub fn corner_reads() -> usize {
    CORNER_READS.with(std::cell::Cell::get)
}

/// The popover's accounts as read last (walk r6, 09: "the bottom of usage doesn't load right away"): drawn at once, read
/// again behind on every opening.
#[derive(Default)]
struct Kept {
    list: Option<Vec<ProviderUsage>>,
    reading: bool,
}
impl gpui::Global for Kept {}

/// Reads the popover's accounts in the background into the kept copy (at launch, and on each opening); one read at a
/// time.
pub fn warm(cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    let fake = cx.try_global::<FakeLimits>().map(|f| f.0.clone());
    let kept = cx.default_global::<Kept>();
    if kept.reading {
        return;
    }
    kept.reading = true;
    CORNER_READS.with(|r| r.set(r.get() + 1));
    let read = cx.background_executor().spawn(async move { providers(&entries_of(&api, fake), &api.account_limits().unwrap_or_default()) });
    cx.spawn(async move |cx| {
        let list = read.await;
        cx.update(|cx| {
            *cx.default_global::<Kept>() = Kept { list: Some(list), reading: false };
            cx.refresh_windows();
        })
    })
    .detach();
}

/// [`warm`] when nothing has been read yet.
pub fn warm_once(cx: &mut App) {
    if cx.try_global::<Kept>().is_none() {
        warm(cx);
    }
}

/// The popover's accounts: the person's ([`entries_of`], the list the page and the ring draw), or the scenes' sample.
pub fn entries(cx: &mut App) -> Vec<Entry> {
    let fake = cx.try_global::<FakeLimits>().map(|f| f.0.clone());
    match nova_data::api(cx) {
        Some(api) => with_today(&api, entries_of(&api, fake)),
        None => scene_entries(fake.as_ref()),
    }
}

/// The scenes' accounts: the sample's, and Antigravity connected with nothing counted on it today (Max's 02).
fn scene_entries(fake: Option<&Rows>) -> Vec<Entry> {
    let mut list = switchable(entries_from(providers::sample(), fake, now_ms()));
    list.push(Entry { id: "acc_antigravity".into(), logo: "antigravity".into(), provider: "Antigravity".into(), name: "Antigravity".into(), ..Default::default() });
    list
}

/// The scenes' sample accounts with their sample limits (Home > Usage keeps these; no store to read).
pub fn sample_entries() -> Vec<Entry> {
    switchable(entries_from(providers::sample(), None, now_ms()))
}

thread_local! {
    static PLAN_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times Home > Usage has read the accounts and plan limits from the store on this thread (tests count them:
/// it reads them when the view opens, in the background, never as it draws).
pub fn plan_reads() -> usize {
    PLAN_READS.with(std::cell::Cell::get)
}

/// What the store's read needs from the app, taken on the UI thread without touching the store: a test's stand-in
/// limits.
pub struct PlanInputs {
    fake: Option<Rows>,
}

pub fn plan_inputs(cx: &mut App) -> PlanInputs {
    PlanInputs { fake: cx.try_global::<FakeLimits>().map(|f| f.0.clone()) }
}

/// Home > Usage's read of [`entries_of`], counted ([`plan_reads`]): safe on the background executor.
pub fn read_entries(api: &nova_data::Api, inputs: PlanInputs) -> Vec<Entry> {
    PLAN_READS.with(|r| r.set(r.get() + 1));
    entries_of(api, inputs.fake)
}

/// The one account list every usage surface draws (Home > Usage, this popover, the footer ring): the core's usage set
/// (`Api::plan_limits`, the accounts Nova holds whose provider is on), in the Providers page's order. A CLI found but
/// never added, its default sign-in, and a provider turned off are not on it.
pub fn entries_of(api: &nova_data::Api, fake: Option<Rows>) -> Vec<Entry> {
    let provs = providers::with_custom(providers::merge(api.accounts_list().unwrap_or_default(), &[]), &api.custom_providers().unwrap_or_default());
    let live = fake.unwrap_or_else(|| api.plan_limits().unwrap_or_default());
    switchable(entries_from(provs, Some(&live), now_ms()).into_iter().filter(|e| live.iter().any(|r| r.account_id == e.id)).collect())
}

/// Marks each entry whose provider has another account in `list` ([`Entry::switchable`]).
fn switchable(mut list: Vec<Entry>) -> Vec<Entry> {
    let kinds: Vec<String> = list.iter().map(|e| e.provider.clone()).collect();
    for e in &mut list {
        e.switchable = kinds.iter().filter(|k| **k == e.provider).count() > 1;
    }
    list
}

fn now_ms() -> i64 {
    nova_data::jiff::Timestamp::now().as_millisecond()
}

/// One signed-in provider as the footer pill and the Usage popover show it (Max, Nov 30: "its not clear and for
/// multiple providers"): the account a new chat of it runs on, its mark and product, its plan when known, and every
/// window that account reported, as the store read them (`Api::account_limits`).
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderUsage {
    pub id: String,
    pub logo: String,
    pub name: String,
    pub plan: Option<String>,
    pub windows: Vec<LimitWindow>,
    /// The account's state, so a number read long ago says when (`limits::as_of`).
    pub state: nova_data::seq_shell::accounts::LimitState,
}

impl ProviderUsage {
    /// The used share (0..1) of its window nearest its limit; `None` with no window.
    pub fn used(&self) -> Option<f32> {
        self.windows.iter().map(|w| (w.used_pct / 100.0).clamp(0.0, 1.0) as f32).reduce(f32::max)
    }
}

/// The signed-in providers in `entries` (the usage set, in the Providers page's order), one each: the account in use
/// (its default, else its first), with that account's windows from `limits`.
pub fn providers(entries: &[Entry], limits: &[AccountLimits]) -> Vec<ProviderUsage> {
    let mut out: Vec<ProviderUsage> = Vec::new();
    let mut seen: Vec<(String, String)> = Vec::new();
    for e in entries {
        let key = (e.logo.clone(), e.provider.clone());
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let pick = entries.iter().find(|x| x.logo == e.logo && x.provider == e.provider && x.is_default).unwrap_or(e);
        let read = limits.iter().find(|a| a.account_id == pick.id);
        let plan = read.and_then(|a| a.plan.clone()).or_else(|| (pick.plan != pick.provider && !pick.plan.is_empty()).then(|| pick.plan.clone()));
        out.push(ProviderUsage {
            id: pick.id.clone(),
            logo: pick.logo.clone(),
            name: product(pick),
            plan,
            windows: read.map(|a| a.windows.clone()).unwrap_or_default(),
            state: read.map(|a| a.state.clone()).unwrap_or(nova_data::seq_shell::accounts::LimitState::Unknown { why: nova_data::seq_shell::accounts::NoNumber::NeverRead }),
        });
    }
    out
}

/// The footer pill's providers (`SidebarModel::usage`).
pub fn marks(list: &[ProviderUsage]) -> Vec<nova_shell::UsageMark> {
    list.iter().map(|p| nova_shell::UsageMark { logo: p.logo.clone().into(), name: p.name.clone().into(), used: p.used() }).collect()
}

/// A stand-in `account_limits` result for tests and shots (the scenes' sample accounts have no store to read).
struct FakeWindows(Vec<AccountLimits>);
impl gpui::Global for FakeWindows {}

pub fn set_fake_windows(rows: Vec<AccountLimits>, cx: &mut App) {
    cx.set_global(FakeWindows(rows));
}

/// The scenes' providers: the sample accounts with the Usage page's sample windows, or a test's stand-ins.
fn scene_providers(cx: &App) -> Vec<ProviderUsage> {
    let fake = cx.try_global::<FakeLimits>().map(|f| f.0.clone());
    let windows = cx.try_global::<FakeWindows>().map(|f| f.0.clone()).unwrap_or_else(|| crate::pages::home::limits::sample(now_ms()));
    providers(&scene_entries(fake.as_ref()), &windows)
}

/// The sample providers the scenes' footer pill draws.
pub fn sample_providers() -> Vec<ProviderUsage> {
    providers(&scene_entries(None), &crate::pages::home::limits::sample(now_ms()))
}

#[allow(clippy::type_complexity)]
static MARKS_KEPT: nova_data::Kept<nova_data::Stamp, Vec<nova_shell::UsageMark>> = nova_data::Kept::new();

fn shares_stamp(data: &std::path::Path) -> nova_data::Stamp {
    let mut stamp = nova_data::usage_stamp(data);
    let acc = data.join("accounts.db");
    let mut wal = acc.clone().into_os_string();
    wal.push("-wal");
    for p in [acc, wal.into()] {
        stamp.push(std::fs::metadata(p).ok().and_then(|m| Some((m.len(), m.modified().ok()?))));
    }
    stamp
}

/// The footer pill's providers on the person's store, where no App is around to ask (the sidebar's model): the list
/// the popover draws. Cached by the mtime/size stamp of `accounts.db` and `usage.db`, so sidebar events never reopen
/// SQLite on a cache hit, and a new reading (a limits probe, a turn's own) is read again.
pub fn marks_of(api: &nova_data::Api) -> Vec<nova_shell::UsageMark> {
    let data = match api.live.get() {
        Some(l) => l.data.clone(),
        None => nova_data::seq_shell::live::data_dir(),
    };
    if !data.join("accounts.db").exists() {
        return Vec::new();
    }
    let stamp = shares_stamp(&data);
    MARKS_KEPT.get(&data, stamp, || marks(&providers(&entries_of(api, None), &api.account_limits().unwrap_or_default())))
}

fn entries_from(provs: Vec<providers::Prov>, live: Option<&Rows>, now: i64) -> Vec<Entry> {
    provs
        .into_iter()
        .flat_map(|p| {
            let logo = providers::harness(&p.kind).to_string();
            let prov = providers::pname(&p);
            p.accounts.into_iter().map(move |a| Entry {
                why: live.and_then(|r| r.iter().find(|x| x.account_id == a.id)).and_then(|x| x.reason),
                as_of: live.and_then(|r| r.iter().find(|x| x.account_id == a.id)).and_then(|x| match x.state {
                    nova_data::seq_shell::accounts::LimitState::AsOf { observed_at } => Some(observed_at),
                    _ => None,
                }),
                unknown: live.and_then(|r| r.iter().find(|x| x.account_id == a.id)).and_then(|x| match x.state {
                    nova_data::seq_shell::accounts::LimitState::Unknown { why } => Some(why),
                    _ => None,
                }),
                limit: match live {
                    Some(r) => r.iter().find(|x| x.account_id == a.id).and_then(|x| x.limit.as_ref()).map(|l| limit_from(l.used_pct, l.resets_at, now)),
                    None => sample_limit(&a.id),
                },
                is_default: a.is_default,
                switchable: false,
                runs: if live.is_none() { sample_today(&a.id).0 } else { 0 },
                tokens: if live.is_none() { sample_today(&a.id).1 } else { 0 },
                plan: a.plan.clone().unwrap_or_else(|| prov.clone()),
                provider: prov.clone(),
                logo: logo.clone(),
                name: a.name,
                id: a.id,
            })
        })
        .collect()
}

/// Below this share left, a meter turns warm.
pub const LOW_LEFT: f32 = 0.20;

/// The meter's fill (BRAND.md 18): the account's provider in its Usage series colour (Claude tangerine, OpenAI grass,
/// Google deep sky, Cursor ink), never the sky; with under a fifth left it turns the bad red. How much is left still
/// reads in the words beside it.
pub fn meter_ink(left: f32, logo: &str, t: &nova_kit::Theme) -> gpui::Hsla {
    if left < LOW_LEFT {
        return t.bad;
    }
    // Google's two programs (Gemini CLI, Antigravity) are two lightness steps of its deep sky.
    match logo {
        "antigravity" => crate::pages::home::usage::series(Some(nova_kit::catalog::Provider::Google), 1, t),
        _ => crate::pages::home::usage::provider_ink(nova_kit::catalog::provider_of(logo), t),
    }
}

fn bar(share: f32, logo: &str, cx: &App) -> gpui::Div {
    let t = cx.theme();
    let share = share.clamp(0., 1.);
    div().w_full().h(u(METER_H)).rounded_full().bg(t.fill).child(div().w(gpui::relative(share)).h_full().rounded_full().bg(meter_ink(share, logo, t)))
}

/// A quiet meter's track (Max, Nov 27 walk, 201d): Details' groups are the `fill` grey, the brand meter's own track, so
/// it vanished there. The toggle's off track holds 1.5:1 on page and card and stands off the grey.
pub fn quiet_track(t: &nova_kit::Theme) -> gpui::Hsla {
    t.toggle_off
}

/// A quiet usage meter's fill: ink, and the warning tone only with under a fifth left.
pub fn quiet_ink(left: f32, t: &nova_kit::Theme) -> gpui::Hsla {
    if left < LOW_LEFT {
        t.warn
    } else {
        t.text3
    }
}

/// The thin neutral meter Details draws (usage and context alike): `share` filled in `ink`.
pub fn quiet_bar(share: f32, ink: gpui::Hsla, cx: &App) -> gpui::Div {
    let share = share.clamp(0., 1.);
    div().w_full().h(u(QUIET_METER_H)).rounded_full().bg(quiet_track(cx.theme())).child(div().w(gpui::relative(share)).h_full().rounded_full().bg(ink))
}

/// How the no-limit line names an account: with its provider, since names repeat across providers ("Personal" on
/// Claude and on ChatGPT).
pub fn none_word(e: &Entry) -> String {
    if e.provider.is_empty() || e.provider == e.name {
        e.name.clone()
    } else {
        format!("{} ({})", e.name, e.provider)
    }
}

/// One click on "Use": the account becomes its provider's default (new chats run on it), and every usage surface reads
/// the list again.
fn make_default(id: &str, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    if let Err(e) = api.accounts_set_default(id) {
        crate::pages::settings::providers::failed("Could not switch to it", e, cx);
        return;
    }
    crate::pages::home::real::plans_changed(cx);
    cx.refresh_windows();
}

/// One account's row: also Home > Usage's plan limits card (777), so the page and the popover read the same.
/// One-click switch, beside an account that shares its provider with another: "In use" on the one a new chat runs on,
/// a Use button on the others (Home > Usage's section heads and the account rows).
pub fn use_mark(e: &Entry, cx: &App) -> Option<AnyElement> {
    if !e.switchable {
        return None;
    }
    let t = cx.theme();
    let id = e.id.clone();
    if e.is_default {
        let sel = format!("usage-in-use-{id}");
        return Some(label(IN_USE, Role::META, t.text2).flex_none().debug_selector(move || sel).into_any_element());
    }
    let sel = format!("usage-use-{id}");
    let button = Button::quiet_text(gpui::SharedString::from(format!("usage-use-{id}")), USE).on_click(move |_, _, cx| {
        cx.stop_propagation();
        make_default(&id, cx)
    });
    Some(div().flex_none().debug_selector(move || sel).child(button).into_any_element())
}

pub fn row(e: &Entry, cx: &App) -> AnyElement {
    row_of(e, false, cx)
}

/// An account's row inside a grey Details group: the same row, smaller type and the quiet meter.
pub fn quiet_row(e: &Entry, cx: &App) -> AnyElement {
    row_of(e, true, cx)
}

fn row_of(e: &Entry, quiet: bool, cx: &App) -> AnyElement {
    let t = cx.theme();
    let id = e.id.clone();
    let head = div()
        .flex()
        .items_center()
        .gap(u(8.))
        .child(crate::pages::settings::ui::brand(&e.logo, if quiet { POPOVER_LOGO } else { 20. }, cx))
        // Max, Nov 23 (04): a long name ran its plan under "67% left". The name and plan give way, cut with an ellipsis,
        // and the percent keeps its width.
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .flex()
                .items_baseline()
                .gap(u(6.))
                .debug_selector({
                    let id = id.clone();
                    move || format!("usage-who-{id}")
                })
                .child(label(e.name.clone(), Role::CONTROL, t.text1).flex_shrink_0().max_w(gpui::relative(0.7)).whitespace_nowrap().overflow_hidden().text_ellipsis())
                .child(label(e.plan.clone(), Role::META, t.text2).min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis()),
        )
        .children(use_mark(e, cx))
        .children(e.limit.map(|l| {
            label(left_text(l), if quiet { Role::CONTROL } else { Role::CONTROL_LARGE }, t.text1).flex_none().whitespace_nowrap().debug_selector({
                let id = id.clone();
                move || format!("usage-left-{id}")
            })
        }));
    let mut r = div().flex().flex_col().gap(u(if quiet { POPOVER_ROW_GAP } else { USAGE_ROW_GAP })).py(u(USAGE_ROW_PAD_Y)).debug_selector(move || format!("usage-row-{id}")).child(head);
    // Every row keeps the same skeleton (Max, Nov 16): head, track, status — a plan with no data
    // fills none and says so where the reset sits, not in the number's slot.
    let rid = e.id.clone();
    let left = e.limit.map_or(0., |l| l.left_pct as f32 / 100.);
    r = r.child(if quiet { quiet_bar(left, quiet_ink(left, t), cx) } else { bar(left, &e.logo, cx) }).child(match e.limit {
        Some(l) => {
            let words = match as_of_text(e, now_ms()) {
                Some(at) => format!("{}, {at}", reset_text(l)),
                None => reset_text(l),
            };
            label(words, Role::META, t.text2).debug_selector(move || format!("usage-reset-{rid}"))
        }
        None => label(unknown_text(e), Role::META, t.text3).debug_selector(move || format!("usage-none-{rid}")),
    });
    // Antigravity keeps its sign-in in the keychain: read only after this press, so macOS asks right here.
    if e.why == Some(nova_data::seq_usage::ProbeReason::NeedsKeychain) {
        let bid = format!("usage-keychain-{}", e.id);
        let sel = format!("usage-keychain-{}", e.id);
        r = r.child(div().flex().debug_selector(move || sel).child(Button::quiet_text(gpui::SharedString::from(bid), KEYCHAIN_BUTTON).on_click(|_, _, cx| {
            nova_data::antigravity_use_keychain(cx);
        })));
    }
    r.into_any_element()
}

/// The accounts as the popover and Home > Usage list them (Max, Nov 23: one line per idle account read as noise): a row
/// for each account with a limit, a run today or something to press, then one quiet line naming every account with no
/// limit and no run today, each name's reason on hover.
pub fn account_rows(list: &[Entry], cx: &App) -> Vec<AnyElement> {
    let t = cx.theme();
    let quiet = |e: &&Entry| e.limit.is_none() && e.runs == 0 && e.why != Some(nova_data::seq_usage::ProbeReason::NeedsKeychain);
    let mut out: Vec<AnyElement> = list.iter().filter(|e| !quiet(e)).map(|e| row(e, cx)).collect();
    let none: Vec<&Entry> = list.iter().filter(quiet).collect();
    if !none.is_empty() {
        let mut line = div().debug_selector(|| "usage-none".into()).py(u(USAGE_ROW_PAD_Y)).flex().flex_wrap().items_baseline().gap_x(u(4.)).child(label(IDLE_LINE, Role::META, t.text3).debug_selector(|| format!("usage-says:{IDLE_LINE}")));
        let n = none.len();
        for (i, e) in none.into_iter().enumerate() {
            let id = e.id.clone();
            let word = if i + 1 == n { none_word(e) } else { format!("{},", none_word(e)) };
            line = line.child(
                div()
                    .id(gpui::SharedString::from(format!("usage-none-{id}")))
                    .debug_selector(move || format!("usage-none-{id}"))
                    .tooltip(nova_kit::overlays::Tooltip::text(format!("{}: {}", none_word(e), unknown_text(e))))
                    .child(label(word, Role::META, t.text3)),
            );
        }
        out.push(line.into_any_element());
    }
    out
}

/// The product a person knows an account by (Claude's plan is spent in Claude Code); a custom endpoint keeps its name.
fn product(e: &Entry) -> String {
    let product = match e.logo.as_str() {
        "claude" => "Claude Code",
        "codex" => "Codex",
        "antigravity" => "Antigravity",
        "cursor" => "Cursor",
        _ => return e.provider.clone(),
    };
    if e.provider == providers::provider_name(&e.logo) {
        product.into()
    } else {
        e.provider.clone()
    }
}

fn open_limits(window: &mut Window, cx: &mut App) {
    overlays::close(window, cx);
    crate::pages::settings::navigate(Route::Home, window, cx);
    home::state(cx);
    cx.global_mut::<home::HomeState>().usage_view = home::UsageView::Limits;
    home::open_tab(Tab::Usage, window, cx);
}

/// A pressable block of the popover, which opens Usage.
fn pressable(id: String, cx: &App) -> gpui::Stateful<gpui::Div> {
    let hover = cx.theme().hover;
    let sel = id.clone();
    div()
        .id(gpui::SharedString::from(id))
        .debug_selector(move || sel)
        .rounded(u(radius::ROW))
        .px(u(POPOVER_ROW_PAD))
        .py(u(POPOVER_ROW_PAD))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .on_click(|_, w, cx| open_limits(w, cx))
}

/// What a provider with no window says (Max, Nov 30).
pub const NO_LIMIT: &str = "No limit reported";
/// The popover's foot, which opens Home > Usage.
pub const SEE_USAGE: &str = "See usage";
/// What the popover says with no provider signed in.
pub const NO_PROVIDER: &str = "No provider signed in";
/// The popover's head, over the providers.
pub const HEAD: &str = "Usage";
/// A row's windows sit under its name, past the mark and its gap.
const POPOVER_INDENT: f32 = POPOVER_LOGO + 10.;
/// The width a window's row has: the popover's, less its padding, the row's and the indent.
const WINDOW_W: f32 = WIDTH - 2. * CORNER_PAD_Y - 2. * POPOVER_ROW_PAD - POPOVER_INDENT;
/// Between a window row's columns.
const COL_GAP: f32 = 8.;
/// The narrowest a window's bar draws: past it a label takes its own line, which no label of the providers' own sets
/// needs ([`popover_label`]).
const BAR_MIN_W: f32 = 96.;
/// The reset glyph before a countdown, and the gap between them (BRAND 6's 4, `sp_2`).
const RESET_GLYPH: f32 = 12.;
const RESET_GAP: f32 = 4.;

/// A window's label as the popover says it (coordinator on pop4: "Drop the Gemini prefix in the popover, since the
/// header already says Antigravity", so the rows read "5-hour", "Weekly", "Credits"): the core's label in its parts
/// (never a middle dot), Antigravity's "Gemini" family dropped and "Gemini Argon" said "Argon", its shared quota
/// "Shared", and the monthly credit limit "Credits".
pub fn popover_label(logo: &str, label: &str) -> String {
    let parts: Vec<&str> = label.split(['\u{b7}', '|']).map(str::trim).filter(|p| !p.is_empty()).collect();
    if parts == ["Monthly credit limit"] {
        return "Credits".into();
    }
    let kept: Vec<&str> = if logo == "antigravity" {
        parts
            .iter()
            .filter(|p| **p != "Gemini")
            .map(|p| match *p {
                "Claude & GPT (shared)" => "Shared",
                p => p.strip_prefix("Gemini ").unwrap_or(p),
            })
            .collect()
    } else {
        parts.clone()
    };
    let kept = if kept.is_empty() { parts } else { kept };
    kept.join(nova_kit::typeface::SEP)
}

/// "71%": a window's used share, rounded, the number alone (Max, Nov 30 00:41: "just the percentage. You don't have to
/// use the word use").
pub fn percent_text(w: &LimitWindow) -> String {
    format!("{}%", w.used_pct.round().clamp(0.0, 100.0) as u32)
}

/// How long until a window resets (Max, Nov 30 00:41: "an icon for like a circle, I guess, for reset... and then just
/// a timer on that"): "45m" under an hour, "2h 14m" under a day, "3d 4h" past it, a zero part dropped and a part minute
/// counted as one; `None` once the reset is here.
pub fn countdown(at_ms: i64, now_ms: i64) -> Option<String> {
    let left = at_ms - now_ms;
    if left <= 0 {
        return None;
    }
    let min = (left + 59_999) / 60_000;
    let (d, h, m) = (min / 1440, min % 1440 / 60, min % 60);
    Some(match (d, h, m) {
        (0, 0, m) => format!("{m}m"),
        (0, h, 0) => format!("{h}h"),
        (0, h, m) => format!("{h}h {m}m"),
        (d, 0, _) => format!("{d}d"),
        (d, h, _) => format!("{d}d {h}h"),
    })
}

/// `s` as `parted` draws it in META: each part's width and the gaps between them.
fn parted_w(s: &str, window: &Window) -> f32 {
    let parts: Vec<&str> = s.split(nova_kit::typeface::SEP).collect();
    parts.iter().map(|p| nova_kit::typeface::text_width(p, Role::META, window)).sum::<f32>() + nova_kit::typeface::SEP_GAP * (parts.len() as f32 - 1.)
}

/// The columns every window row of one popover shares, so the bars line up and the percents end on one line: the
/// labels that fit beside a bar of at least [`BAR_MIN_W`], the percent ("100%" fits) and the widest reset.
pub struct Columns {
    label: f32,
    pct: f32,
    reset: f32,
    /// The labels that draw in the label column; the rest take their own line.
    fits: std::collections::HashSet<String>,
}

pub fn columns(list: &[ProviderUsage], now: i64, window: &Window) -> Columns {
    let windows = || list.iter().flat_map(|p| p.windows.iter());
    let pct = nova_shell::sidebar::figures_w("100%", window);
    let reset = windows().filter_map(|w| countdown(w.resets_at?, now)).map(|c| RESET_GLYPH + RESET_GAP + nova_shell::sidebar::figures_w(&c, window)).fold(0., f32::max);
    let gaps = COL_GAP * (1. + if reset > 0. { 1. } else { 0. });
    let room = WINDOW_W - pct - reset - gaps - BAR_MIN_W - COL_GAP;
    let labels = || list.iter().flat_map(|p| p.windows.iter().map(|w| popover_label(&p.logo, &w.label)));
    let fit: Vec<(String, f32)> = labels().map(|l| {
        let w = parted_w(&l, window);
        (l, w)
    })
    .filter(|(_, w)| *w <= room)
    .collect();
    let label = fit.iter().map(|(_, w)| *w).fold(0., f32::max);
    Columns { label: label.ceil(), pct: pct.ceil(), reset: reset.ceil(), fits: fit.into_iter().map(|(l, _)| l).collect() }
}

/// One window of a provider's row (Max, Nov 30 00:41): its label, a bar of its used share (quiet ink, the warning tone at
/// 90% and up), the percent and the reset glyph with its countdown, in the popover's shared [`Columns`]. A label wider
/// than its column takes a line of its own over the rest; never cut.
fn window_line(p: &ProviderUsage, w: &LimitWindow, cols: &Columns, now: i64, cx: &App) -> AnyElement {
    let t = cx.theme();
    let (id, wid) = (p.id.clone(), w.id.clone());
    let used = (w.used_pct / 100.0).clamp(0.0, 1.0) as f32;
    let warn = used >= nova_shell::sidebar::WARN_USED;
    let ink = if warn { t.warn } else { t.text3 };
    let lsel = format!("usage-label-{id}-{wid}");
    let said = popover_label(&p.logo, &w.label);
    let fits = cols.fits.contains(&said);
    let wsel = format!("usage-label-words-{id}-{wid}:{said}");
    let name = div().flex_none().debug_selector(move || lsel).child(nova_kit::typeface::parted(said, Role::META, t.text2).whitespace_nowrap().debug_selector(move || wsel));
    let (inline, own) = if fits { (Some(name), None) } else { (None, Some(name)) };
    let (tsel, bsel) = (format!("usage-tone-{id}-{wid}:{}", if warn { "warn" } else { "ink" }), format!("usage-bar-{id}-{wid}"));
    let fill = div().debug_selector(move || tsel).w(gpui::relative(used)).h_full().rounded_full().bg(ink);
    let bar = div().debug_selector(move || bsel).flex_1().min_w_0().h(u(POPOVER_BAR_H)).rounded_full().bg(quiet_track(t)).child(fill);
    let pct = percent_text(w);
    let psel = format!("usage-pct-{id}-{wid}:{pct}");
    let pct = div().flex_none().w(u(cols.pct)).flex().justify_end().child(nova_kit::typeface::figures(pct, Role::META, t.text1).whitespace_nowrap().debug_selector(move || psel));
    let reset = (cols.reset > 0.).then(|| {
        let when = w.resets_at.and_then(|at| countdown(at, now)).map(|c| {
            let (gsel, csel) = (format!("usage-reset-glyph-{id}-{wid}"), format!("usage-countdown-{id}-{wid}:{c}"));
            div()
                .flex()
                .items_center()
                .gap(u(RESET_GAP))
                .child(div().flex_none().size(u(RESET_GLYPH)).debug_selector(move || gsel).child(nova_kit::icons::icon("refresh", RESET_GLYPH, t.text3)))
                .child(nova_kit::typeface::figures(c, Role::META, t.text3).whitespace_nowrap().debug_selector(move || csel))
        });
        div().flex_none().w(u(cols.reset)).flex().items_center().children(when)
    });
    let line = div()
        .flex()
        .items_center()
        .gap(u(COL_GAP))
        .when(cols.label > 0., |d| d.child(div().flex_none().w(u(cols.label)).children(inline)))
        .child(bar)
        .child(pct)
        .children(reset);
    let sel = format!("usage-window-{}-{}", p.id, w.id);
    div().debug_selector(move || sel).flex().flex_col().gap(u(2.)).children(own).child(line).into_any_element()
}

/// One provider's row (Max, Nov 30): its mark, its name and its plan when known, then each window it reports, or that
/// it reports none. The row opens Usage's Limits.
fn provider_row(p: &ProviderUsage, cols: &Columns, now: i64, cx: &App) -> AnyElement {
    let t = cx.theme().clone();
    let id = p.id.clone();
    let psel = format!("usage-product-{id}:{}", p.name);
    let plan = p.plan.clone().map(|plan| {
        let sel = format!("usage-plan-{id}:{plan}");
        label(plan, Role::META, t.text3).min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis().debug_selector(move || sel)
    });
    let who = div().flex_1().min_w_0().flex().items_baseline().gap(u(6.)).child(label(p.name.clone(), Role::CONTROL, t.text1).flex_none().whitespace_nowrap().debug_selector(move || psel)).children(plan);
    let head = div().flex().items_center().gap(u(10.)).child(div().flex_none().size(u(POPOVER_LOGO)).child(crate::pages::settings::ui::brand(&p.logo, POPOVER_LOGO, cx))).child(who);
    let body = div().pl(u(POPOVER_INDENT)).flex().flex_col().gap(u(6.));
    let body = if p.windows.is_empty() {
        let sel = format!("usage-nolimit-{id}");
        body.child(label(NO_LIMIT, Role::META, t.text3).debug_selector(move || sel))
    } else {
        body.children(p.windows.iter().map(|w| window_line(p, w, cols, now, cx)))
    };
    pressable(format!("usage-row-{id}"), cx).flex().flex_col().gap(u(POPOVER_ROW_GAP)).child(head).child(body).into_any_element()
}

/// What the popover shows before its first read lands: one quiet line in a row's shape, nothing moving.
fn loading(cx: &App) -> AnyElement {
    let t = cx.theme();
    let pill = |w: f32, h: f32| div().flex_none().w(u(w)).h(u(h)).rounded_full().bg(t.fill);
    div()
        .debug_selector(|| "usage-corner-loading".into())
        .px(u(POPOVER_ROW_PAD))
        .py(u(POPOVER_ROW_PAD))
        .flex()
        .flex_col()
        .gap(u(POPOVER_ROW_GAP))
        .child(div().flex().items_center().gap(u(10.)).child(pill(POPOVER_LOGO, POPOVER_LOGO)).child(pill(84., 8.)))
        .child(div().pl(u(POPOVER_INDENT)).child(pill(WINDOW_W, POPOVER_BAR_H)))
        .into_any_element()
}

/// The providers in the footer pill's order, nearest their limit first (`nova_shell::sidebar::pill_order`), so the
/// popover lists them as the pill draws them.
pub fn nearest_first(list: Vec<ProviderUsage>) -> Vec<ProviderUsage> {
    let order = nova_shell::sidebar::pill_order(&marks(&list));
    order.into_iter().map(|i| list[i].clone()).collect()
}

/// How a refresh reads the limits again: on the person's data the probe, waited for ([`nova_data::limits_probe_now`]);
/// a test sets its own ([`set_read_again`]).
type ReadAgain = std::rc::Rc<dyn Fn(&mut App) -> gpui::Task<()>>;
struct ReadAgainWith(ReadAgain);
impl gpui::Global for ReadAgainWith {}

pub fn set_read_again(f: impl Fn(&mut App) -> gpui::Task<()> + 'static, cx: &mut App) {
    cx.set_global(ReadAgainWith(std::rc::Rc::new(f)));
}

/// A refresh is running.
#[derive(Default)]
struct Refreshing(bool);
impl gpui::Global for Refreshing {}

pub fn refreshing(cx: &App) -> bool {
    cx.try_global::<Refreshing>().is_some_and(|r| r.0)
}

/// The Usage refresh (Max, Nov 30 00:41: "There should be a button... click refresh"), the popover's and Home >
/// Usage's: reads every provider's limits again now, one at a time; when it is done the popover, the pill and Usage
/// read them.
pub fn refresh_limits(cx: &mut App) {
    if refreshing(cx) {
        return;
    }
    let job = match cx.try_global::<ReadAgainWith>().map(|f| f.0.clone()) {
        Some(f) => f(cx),
        None => nova_data::limits_probe_now(cx),
    };
    cx.default_global::<Refreshing>().0 = true;
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        job.await;
        cx.update(|cx| {
            cx.default_global::<Refreshing>().0 = false;
            warm(cx);
            crate::pages::home::real::plans_changed(cx);
            cx.refresh_windows();
        })
    })
    .detach();
}

/// Shots: a refresh running, held there (its read never ends in the shot's life).
pub fn hold_refresh(cx: &mut App) {
    set_read_again(|cx| cx.background_executor().timer(std::time::Duration::from_secs(3600)), cx);
    refresh_limits(cx);
}

/// The refresh button (`id`, also its selector): the kit's refresh glyph, which `press` runs; while a refresh runs, the
/// kit's loading ring in its place (`<id>-busy`), a wait the person started (MOTION.md, Loading).
pub fn refresh_button(id: &'static str, press: fn(&mut Window, &mut App), window: &mut Window, cx: &App) -> AnyElement {
    if refreshing(cx) {
        let busy = format!("{id}-busy");
        return div()
            .flex_none()
            .size(u(28.))
            .flex()
            .items_center()
            .justify_center()
            .debug_selector(move || busy)
            .child(nova_kit::controls::loading_ring(16., cx.theme().text3, window, cx))
            .into_any_element();
    }
    div()
        .id(gpui::SharedString::from(format!("{id}-tip")))
        .flex_none()
        .debug_selector(move || id.into())
        .tooltip(nova_kit::overlays::Tooltip::text("Refresh"))
        .child(Button::icon_only(id, "refresh").on_click(move |_, window, cx| press(window, cx)))
        .into_any_element()
}

/// The Usage popover (Max, Nov 30): its head with the refresh at the top right, a row per signed-in provider in the
/// pill's order, nearest its limit first, and "See usage" at its foot.
fn content(window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let head = div()
        .debug_selector(|| "usage-corner-head".into())
        .flex()
        .items_center()
        .justify_between()
        .pl(u(POPOVER_ROW_PAD))
        .child(label(HEAD, Role::META, t.text3).debug_selector(|| format!("usage-corner-title:{HEAD}")))
        .child(refresh_button("usage-corner-refresh", |_, cx| refresh_limits(cx), window, cx));
    let col = div().w(u(WIDTH)).px(u(CORNER_PAD_Y)).py(u(CORNER_PAD_Y)).flex().flex_col().child(head);
    let list = match nova_data::api(cx) {
        // The person's: the copy read last, never a read as it draws.
        Some(_) => match cx.try_global::<Kept>().and_then(|k| k.list.clone()) {
            Some(list) => list,
            None => return col.child(loading(cx)).into_any_element(),
        },
        None => scene_providers(cx),
    };
    let list = nearest_first(list);
    let now = now_ms();
    let cols = columns(&list, now, window);
    let mut col = col;
    if list.is_empty() {
        col = col.child(div().px(u(POPOVER_ROW_PAD)).py(u(POPOVER_ROW_PAD)).child(label(NO_PROVIDER, Role::META, t.text3).debug_selector(|| "usage-empty".into())));
    }
    let foot = div().mt(u(sp_2)).pt(u(sp_2)).border_t(nova_kit::units::hair(1.)).border_color(t.hairline).child(pressable("usage-see".into(), cx).child(label(SEE_USAGE, Role::META, t.text1)));
    col.children(list.iter().map(|p| provider_row(p, &cols, now, cx))).child(foot).into_any_element()
}

/// Opens the popover over `at` (the footer pill, or the profile row), on its top side.
pub fn open(at: Rect, window: &mut Window, cx: &mut App) {
    warm(cx);
    overlays::open(Overlay::popover(POPOVER, at, Placement::new(Side::Top, Align::Start).gap(6.), content), window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The meter is a real bar, 8 px, not the 3 px hairline (owner, Nov 17 walk). It fills in the provider's Usage
    /// colour and turns the bad red when low (Max, Nov 23).
    #[test]
    fn the_meter_is_the_providers_colour_and_red_when_low() {
        use crate::pages::home::usage::series;
        use nova_kit::catalog::Provider;
        for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
            for (logo, p, step) in [("claude", Provider::Anthropic, 0), ("codex", Provider::OpenAI, 0), ("cursor", Provider::Cursor, 0), ("gemini", Provider::Google, 0), ("antigravity", Provider::Google, 1)] {
                assert_eq!(meter_ink(0.5, logo, &t), series(Some(p), step, &t), "{logo}: its provider's colour");
                assert_eq!(meter_ink(0.10, logo, &t), t.bad, "{logo}: under a fifth left turns the bad red");
            }
        }
        assert_eq!(METER_H, 8.);
    }

    /// Max, Nov 27 walk (201d): in Details the usage rows drew the brand meter's orange and green bars on a track the
    /// grey of the group under them. Quiet: a neutral track that stands off that grey, an ink fill, the warning tone
    /// only near the limit. The brand meter keeps its own colours and its track still reads on the page.
    #[test]
    fn a_quiet_meter_reads_on_the_grey_group_and_warns_only_near_the_limit() {
        fn lum(c: gpui::Hsla) -> f32 {
            let r = gpui::Rgba::from(c);
            let f = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * f(r.r) + 0.7152 * f(r.g) + 0.0722 * f(r.b)
        }
        fn over(top: gpui::Hsla, under: gpui::Hsla) -> gpui::Hsla {
            let (a, b) = (gpui::Rgba::from(top), gpui::Rgba::from(under));
            let m = |x: f32, y: f32| x * a.a + y * (1. - a.a);
            gpui::Rgba { r: m(a.r, b.r), g: m(a.g, b.g), b: m(a.b, b.b), a: 1. }.into()
        }
        let ratio = |a: gpui::Hsla, b: gpui::Hsla| {
            let (x, y) = (lum(a), lum(b));
            (x.max(y) + 0.05) / (x.min(y) + 0.05)
        };
        for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
            let track = over(quiet_track(&t), t.fill);
            assert!(ratio(track, t.fill) >= 1.3, "{:?}: the track stands off the group's grey: {:.2}:1", t.mode, ratio(track, t.fill));
            assert!(ratio(over(t.fill, t.bg), t.bg) >= 1.03, "{:?}: control: the brand track still reads on the page", t.mode);
            for logo in ["claude", "codex"] {
                assert_ne!(quiet_ink(0.6, &t), meter_ink(0.6, logo, &t), "{:?} {logo}: no provider colour in Details", t.mode);
            }
            assert_eq!(quiet_ink(0.6, &t), t.text3, "ink at rest");
            assert_eq!(quiet_ink(0.10, &t), t.warn, "the warning tone near the limit");
        }
    }

    /// Max's shot (05): "No limit data for Team key, Personal" sat under "Personal ChatGPT Pro" and read as both. Names
    /// repeat across providers, so the line names each account with its provider.
    #[test]
    fn the_no_limit_line_names_the_provider() {
        let e = |name: &str, provider: &str| Entry { name: name.into(), provider: provider.into(), ..Default::default() };
        assert_eq!(none_word(&e("Personal", "Cursor")), "Personal (Cursor)");
        assert_eq!(none_word(&e("Team key", "Claude")), "Team key (Claude)");
        assert_eq!(none_word(&e("Antigravity", "Antigravity")), "Antigravity", "a provider's own default account says it once");
        assert_eq!(none_word(&e("Solo", "")), "Solo");
        let sample = sample_entries();
        let mut seen: Vec<String> = sample.iter().map(none_word).collect();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), sample.len(), "every sample account reads apart: {seen:?}");
    }

    /// Max, Nov 23 (04): a long account name ran its plan ("ChatGPT Free") under "67% left". In the popover's width the
    /// name and plan end before the percent starts, however long the name. And the accounts with no limit data share
    /// one quiet line, each named once, not a "No limit data" row each.
    #[gpui::test]
    fn a_long_name_never_runs_under_the_percent_and_no_data_is_one_line(cx: &mut gpui::TestAppContext) {
        struct Probe(Vec<Entry>);
        impl gpui::Render for Probe {
            fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
                div().w(u(WIDTH)).px(u(CORNER_PAD_X)).flex().flex_col().children(account_rows(&self.0, cx))
            }
        }
        let e = |id: &str, name: &str, plan: &str, limit: Option<Limit>| Entry { id: id.into(), logo: "codex".into(), provider: "Codex".into(), name: name.into(), plan: plan.into(), limit, why: None, ..Default::default() };
        let list = vec![
            e("long", "a-very-long-address-for-the-account@example.com", "ChatGPT Free", Some(Limit { left_pct: 67, resets_in_min: Some(18 * 1440) })),
            e("g", "Account 1", "Google", None),
            e("p", "pro@example.com", "Pro", None),
        ];
        cx.update(nova_kit::theme::init);
        let (_, cx) = cx.add_window_view(|_, _| Probe(list));
        cx.run_until_parked();
        let who = cx.debug_bounds("usage-who-long").expect("the name and plan");
        let left = cx.debug_bounds("usage-left-long").expect("67% left");
        assert!(who.right() <= left.left(), "the name and plan end before the percent: {who:?} {left:?}");
        let none = cx.debug_bounds("usage-none").expect("one no-data line");
        assert!(cx.debug_bounds("usage-none-g").is_some() && cx.debug_bounds("usage-none-p").is_some(), "both named in it");
        assert!(cx.debug_bounds("usage-row-g").is_none() && cx.debug_bounds("usage-row-p").is_none(), "no row each");
        assert!(none.top() >= left.bottom(), "under the account with data");
    }

    /// Walk Nov 27 1255 (S2, 02.png): the popover said "No limit data for Antigravity" while Max was using it. A
    /// provider that reports no limits shows what Nova counted today, never a dead sentence; a real reason (signed out,
    /// the keychain) still wins.
    #[test]
    fn a_provider_without_limits_says_what_nova_counted_today() {
        let ag = |runs, tokens| Entry { id: "ag".into(), logo: "antigravity".into(), provider: "Antigravity".into(), name: "Antigravity".into(), runs, tokens, ..Default::default() };
        assert_eq!(unknown_text(&ag(3, 48_600)), "3 runs, 49k tokens today");
        assert_eq!(unknown_text(&ag(1, 900)), "1 run, 900 tokens today");
        assert_eq!(unknown_text(&ag(0, 0)), "No runs today");
        let probed = Entry { why: Some(nova_data::seq_usage::ProbeReason::Ok), ..ag(2, 1_500_000) };
        assert_eq!(unknown_text(&probed), "2 runs, 1.5M tokens today");
        let signed_out = Entry { why: Some(nova_data::seq_usage::ProbeReason::SignedOut), ..ag(2, 10) };
        assert_eq!(unknown_text(&signed_out), "Signed out");
        for e in [ag(0, 0), ag(4, 10), probed] {
            assert!(!unknown_text(&e).contains("No limit data"), "{e:?}");
        }
    }

    /// Contract change (Max, Nov 30: "at the foot, See usage, which opens Home > Usage"; was Nov 27's no footer links):
    /// the popover is one row per signed-in provider named by its product, the account in use only; a row still opens
    /// Usage's Limits, and "See usage" at the foot opens Home > Usage.
    #[gpui::test]
    fn the_popover_is_a_row_per_provider_with_see_usage_at_its_foot(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::NewThread, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        cx.update(|w, cx| open(Rect { x: 20., y: 600., w: 176., h: 40. }, w, cx));
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let products: Vec<String> = cx.debug_selectors().into_iter().map(|(s, _)| s).filter(|s| s.starts_with("usage-product-")).collect();
        assert_eq!(products.len(), 4, "Claude, Codex, Cursor and Antigravity: {products:?}");
        assert!(cx.debug_bounds("usage-product-acc_claude_work:Claude Code").is_some(), "a row is named by its product");
        assert!(cx.debug_bounds("usage-product-acc_codex_personal:Codex").is_some());
        assert!(cx.debug_bounds("usage-row-acc_claude_key").is_none(), "one row per provider: the account in use");
        let see = cx.debug_bounds("usage-see").expect("See usage");
        let rows: Vec<_> = cx.debug_selectors().into_iter().filter(|(s, _)| s.starts_with("usage-row-")).map(|(_, b)| b).collect();
        assert!(rows.iter().all(|r| r.bottom() <= see.top()), "at the foot: {see:?}");
        cx.simulate_click(see.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), Route::Home);
        cx.update(|_, cx| assert_eq!(home::state(cx).tab, Tab::Usage));
        cx.update(|w, cx| crate::pages::settings::navigate(Route::NewThread, w, cx));
        cx.run_until_parked();
        cx.update(|w, cx| open(Rect { x: 20., y: 600., w: 176., h: 40. }, w, cx));
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let row = cx.debug_bounds("usage-row-acc_claude_work").expect("the row");
        cx.simulate_click(row.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), Route::Home);
        cx.update(|_, cx| {
            let s = home::state(cx);
            assert_eq!((s.tab, s.usage_view), (Tab::Usage, home::UsageView::Limits));
        });
    }

    fn window(id: &str, used: f64, resets_at: Option<i64>) -> LimitWindow {
        LimitWindow { id: id.into(), kind: nova_data::seq_usage::LimitKind::Session, label: id.into(), used_pct: used, resets_at, window_mins: None, observed_at: now_ms() }
    }

    fn read(id: &str, plan: Option<&str>, windows: Vec<LimitWindow>) -> AccountLimits {
        AccountLimits { account_id: id.into(), provider: String::new(), account_label: String::new(), plan: plan.map(Into::into), state: nova_data::seq_shell::accounts::LimitState::Fresh, reason: None, windows }
    }

    /// Contract change (Max, Nov 30: "one row per provider... a provider with no window says No limit reported"; was
    /// walk r6's list of only the plans with a limit): every signed-in provider is listed once, in the page's order, on
    /// the account a new chat of it runs on, with that account's windows and plan; another account's never.
    #[test]
    fn every_signed_in_provider_is_listed_once_on_its_account_in_use() {
        let e = |logo: &str, provider: &str, id: &str, is_default: bool| Entry { id: id.into(), logo: logo.into(), provider: provider.into(), name: id.into(), plan: provider.into(), is_default, ..Default::default() };
        let entries = [e("claude", "Claude", "key", false), e("claude", "Claude", "work", true), e("codex", "Codex", "x", true), e("cursor", "Cursor", "cu", true)];
        let limits = [read("work", Some("Max 20x"), vec![window("session", 71.0, None), window("weekly", 20.0, None)]), read("key", None, vec![window("session", 99.0, None)])];
        let got = providers(&entries, &limits);
        let ids: Vec<&str> = got.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["work", "x", "cu"], "one each, the account in use");
        assert_eq!((got[0].plan.as_deref(), got[0].windows.len(), got[0].used()), (Some("Max 20x"), 2, Some(0.71)), "Claude: its plan and both windows; the nearest its limit is the ring");
        assert!(got.iter().all(|p| p.used() != Some(0.99)), "the key's 99% is not the account in use");
        assert_eq!((got[2].windows.len(), got[2].used(), got[2].plan.as_deref()), (0, None, None), "Cursor reports none: listed, with no number and no made-up plan");
        let m = marks(&got);
        assert_eq!(m.iter().map(|m| (m.logo.as_ref(), m.used)).collect::<Vec<_>>(), [("claude", Some(0.71)), ("codex", None), ("cursor", None)], "the pill reads the same list");
    }

    /// Max, Nov 30 00:41 ("an icon for like a circle, I guess, for reset... and then just a timer on that as well"; was
    /// "resets 3:40 PM"): a window's reset is a countdown, minutes under an hour, hours and minutes under a day, days and
    /// hours past it. A zero part is dropped, a part minute counts as one, and a reset already passed says nothing. The
    /// percent is the number alone ("just the percentage. You don't have to use the word use").
    #[test]
    fn a_reset_is_a_countdown_and_the_percent_is_the_number_alone() {
        let now = 1_800_000_000_000;
        let (m, h, d) = (60_000, 3_600_000, 86_400_000);
        assert_eq!(countdown(now + 45 * m, now).as_deref(), Some("45m"));
        assert_eq!(countdown(now + 2 * h + 14 * m, now).as_deref(), Some("2h 14m"));
        assert_eq!(countdown(now + 3 * d + 4 * h, now).as_deref(), Some("3d 4h"));
        assert_eq!(countdown(now + 3 * d + 4 * h + 30 * m, now).as_deref(), Some("3d 4h"), "past a day, no minutes");
        assert_eq!(countdown(now + 2 * h, now).as_deref(), Some("2h"), "a zero part is dropped");
        assert_eq!(countdown(now + 3 * d + 20 * m, now).as_deref(), Some("3d"));
        assert_eq!(countdown(now + 30_000, now).as_deref(), Some("1m"), "a part minute counts as one");
        assert_eq!(countdown(now + 59 * m + 30_000, now).as_deref(), Some("1h"));
        assert_eq!(countdown(now, now), None, "a reset now or passed says nothing");
        assert_eq!(countdown(now - h, now), None);
        assert_eq!(percent_text(&window("w", 70.6, None)), "71%");
        assert_eq!(percent_text(&window("w", 140.0, None)), "100%");
    }

    /// Opens the Usage popover over the scenes' sample, drawn.
    fn opened(cx: &mut gpui::TestAppContext) -> (gpui::Entity<crate::Nova>, &mut gpui::VisualTestContext) {
        cx.update(nova_kit::theme::init);
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::NewThread, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        cx.update(|w, cx| open(Rect { x: 20., y: 600., w: 176., h: 40. }, w, cx));
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        (nova, cx)
    }

    /// The words the open popover names in its selectors (`usage-...:<words>`).
    fn said(cx: &mut gpui::VisualTestContext) -> Vec<String> {
        cx.debug_selectors().into_iter().filter(|(s, _)| s.starts_with("usage-")).filter_map(|(s, _)| s.split_once(':').map(|(_, w)| w.to_string())).collect()
    }

    /// Max, Nov 30 00:41 ("so much you know resets this day three hours ago... I don't want to say three hours ago...
    /// You don't have to use the word use"): the popover says each window's percent and its countdown, never "used",
    /// "ago" or "as of", a weekday or a clock time. Control: the sample holds a window read hours ago and windows with a
    /// reset, which said "as of 3h ago" and "resets Wed 3:05 PM".
    #[gpui::test]
    fn the_popover_says_no_used_no_ago_and_no_clock_time(cx: &mut gpui::TestAppContext) {
        let now = now_ms();
        let list = sample_providers();
        assert!(list.iter().any(|p| p.windows.iter().any(|w| crate::pages::home::limits::as_of(&p.state, w, now).is_some())), "control: a window read long ago");
        assert!(list.iter().any(|p| p.windows.iter().any(|w| w.resets_at.is_some())), "control: a window with a reset");
        let (_nova, cx) = opened(cx);
        let words = said(cx);
        assert!(words.iter().any(|w| w == "71%"), "control: the percents are named: {words:?}");
        assert!(words.iter().filter(|w| w.ends_with('m') || w.ends_with('h') || w.ends_with('d')).count() >= 2, "control: the countdowns are named: {words:?}");
        for w in &words {
            for bad in ["used", "ago", "as of", "resets", " AM", " PM", "Mon ", "Tue ", "Wed ", "Thu ", "Fri ", "Sat ", "Sun "] {
                assert!(!w.contains(bad), "the popover says {w:?}, with {bad:?}");
            }
        }
    }

    /// Max, Nov 30 00:41: each window is one row: its label, a bar of its used share (about 6 px, round ends; quiet ink,
    /// the warning tone at 90% and up), the percent right-aligned and the reset glyph with its countdown. The rows of a
    /// popover share their columns: every bar on one pair of edges, every percent ending on one line. Under the
    /// provider's head: its mark, its name and its plan when known; a provider with no window says so.
    #[gpui::test]
    fn each_window_is_one_row_of_label_bar_percent_and_countdown(cx: &mut gpui::TestAppContext) {
        struct Probe(Vec<ProviderUsage>);
        impl gpui::Render for Probe {
            fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
                let now = now_ms();
                let cols = columns(&self.0, now, window);
                div().w(u(WIDTH)).px(u(CORNER_PAD_Y)).flex().flex_col().children(self.0.iter().map(|p| provider_row(p, &cols, now, cx)))
            }
        }
        let now = now_ms();
        let at = now + 2 * 3_600_000;
        let p = |id: &str, logo: &str, plan: Option<&str>, windows: Vec<LimitWindow>| ProviderUsage { id: id.into(), logo: logo.into(), name: logo.into(), plan: plan.map(Into::into), windows, state: nova_data::seq_shell::accounts::LimitState::Fresh };
        let list = vec![
            p("c", "claude", Some("Max 20x"), vec![window("session", 38.0, Some(at)), window("weekly", 95.0, Some(at + 3 * 86_400_000))]),
            p("x", "codex", None, vec![window("monthly", 12.4, None)]),
            p("cu", "cursor", None, vec![]),
        ];
        cx.update(nova_kit::theme::init);
        let (_, cx) = cx.add_window_view(|_, _| Probe(list));
        cx.run_until_parked();
        for sel in ["usage-pct-c-session:38%", "usage-countdown-c-session:2h", "usage-pct-c-weekly:95%", "usage-countdown-c-weekly:3d 2h", "usage-pct-x-monthly:12%", "usage-plan-c:Max 20x", "usage-nolimit-cu"] {
            assert!(cx.debug_bounds(sel).is_some(), "{sel}: {:?}", cx.debug_selectors().into_iter().map(|(s, _)| s).filter(|s| s.starts_with("usage-")).collect::<Vec<_>>());
        }
        assert!(cx.debug_selectors().iter().all(|(s, _)| !s.starts_with("usage-countdown-x-")), "no reset reported, no countdown");
        assert!(cx.debug_selectors().iter().all(|(s, _)| !s.starts_with("usage-plan-x")), "no plan known, none said");
        assert!(cx.debug_bounds("usage-tone-c-session:ink").is_some() && cx.debug_bounds("usage-tone-c-weekly:warn").is_some(), "warns at 90% used and over only");
        let bars: Vec<_> = ["c-session", "c-weekly", "x-monthly"].iter().map(|k| cx.debug_bounds(Box::leak(format!("usage-bar-{k}").into_boxed_str())).unwrap()).collect();
        assert!(bars.iter().all(|b| b.left() == bars[0].left() && b.right() == bars[0].right()), "every bar on one pair of edges: {bars:?}");
        assert!(bars.iter().all(|b| f32::from(b.size.height) == POPOVER_BAR_H), "each bar {POPOVER_BAR_H} px: {bars:?}");
        assert_eq!(POPOVER_BAR_H, 6., "about 6 px (was 4)");
        let pcts: Vec<_> = ["c-session:38%", "c-weekly:95%", "x-monthly:12%"].iter().map(|k| cx.debug_bounds(Box::leak(format!("usage-pct-{k}").into_boxed_str())).unwrap()).collect();
        assert!(pcts.iter().all(|p| (f32::from(p.right() - pcts[0].right())).abs() <= 0.5), "the percents end on one line: {pcts:?}");
        let (label, bar, pct, glyph, count) = (
            cx.debug_bounds("usage-label-c-session").unwrap(),
            bars[0],
            pcts[0],
            cx.debug_bounds("usage-reset-glyph-c-session").expect("the reset glyph"),
            cx.debug_bounds("usage-countdown-c-session:2h").unwrap(),
        );
        assert!(label.right() <= bar.left() && bar.right() <= pct.left() && pct.right() <= glyph.left() && glyph.right() <= count.left(), "label, bar, percent, glyph, countdown in a row: {label:?} {bar:?} {pct:?} {glyph:?} {count:?}");
        for b in [label, pct, glyph, count] {
            assert!(b.top() < bar.bottom() && bar.top() < b.bottom(), "on the bar's line: {b:?} {bar:?}");
        }
        let name = cx.debug_bounds("usage-product-c:claude").unwrap();
        assert!((f32::from(label.left() - name.left())).abs() <= 0.5, "the windows sit under the name: {label:?} {name:?}");
        assert!(label.top() >= name.bottom(), "under the head");
    }

    /// Max, Nov 30: with no window from any provider, each row says so, and "See usage" still opens Home > Usage. Was
    /// walk r6's single "Open Usage" line.
    #[gpui::test]
    fn a_provider_with_no_window_says_no_limit_reported(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::NewThread, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        cx.update(|_, cx| set_fake_windows(Vec::new(), cx));
        cx.update(|w, cx| open(Rect { x: 20., y: 600., w: 176., h: 40. }, w, cx));
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        for id in ["acc_claude_work", "acc_codex_personal", "acc_cursor_personal", "acc_antigravity"] {
            let sel: &'static str = Box::leak(format!("usage-nolimit-{id}").into_boxed_str());
            assert!(cx.debug_bounds(sel).is_some(), "{sel}");
        }
        assert!(cx.debug_selectors().iter().all(|(s, _)| !s.starts_with("usage-window-")), "no window drawn");
        let see = cx.debug_bounds("usage-see").unwrap();
        cx.simulate_click(see.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(nova.read_with(cx, |n, _| n.route.clone()), Route::Home);
        cx.update(|_, cx| assert_eq!(home::state(cx).tab, Tab::Usage));
    }

    /// Coordinator on pill3: "Montl" and "Gemini Weel" were window labels cut mid-word; a label is never cut. On pop4:
    /// "Gemini 5-hour" and "Gemini Weekly" took lines of their own while every other row kept one, which broke the grid.
    /// The popover says Antigravity's windows without the "Gemini" its head already implies ("5-hour", "Weekly",
    /// "Credits"), and every window is one line on one grid: the labels whole in one column, then the bars on one pair of
    /// edges.
    #[gpui::test]
    fn every_window_is_one_line_on_one_grid_and_no_label_is_cut(cx: &mut gpui::TestAppContext) {
        let (_nova, cx) = opened(cx);
        let list = sample_providers();
        let mut seen = Vec::new();
        let mut bars = Vec::new();
        for p in &list {
            let row: &'static str = Box::leak(format!("usage-row-{}", p.id).into_boxed_str());
            let row = cx.debug_bounds(row).unwrap_or_else(|| panic!("{}'s row", p.id));
            for w in &p.windows {
                let said = popover_label(&p.logo, &w.label);
                let sel: &'static str = Box::leak(format!("usage-label-{}-{}", p.id, w.id).into_boxed_str());
                let at = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel}"));
                let words: &'static str = Box::leak(format!("usage-label-words-{}-{}:{said}", p.id, w.id).into_boxed_str());
                assert!(cx.debug_bounds(words).is_some(), "{words}");
                let whole = cx.update(|win, _| parted_w(&said, win));
                assert!(f32::from(at.size.width) >= whole - 0.5, "{said}: drawn whole ({:?}, needs {whole})", at.size.width);
                let bar: &'static str = Box::leak(format!("usage-bar-{}-{}", p.id, w.id).into_boxed_str());
                let bar = cx.debug_bounds(bar).expect("its bar");
                let line: &'static str = Box::leak(format!("usage-window-{}-{}", p.id, w.id).into_boxed_str());
                let line = cx.debug_bounds(line).expect("its row");
                assert!(at.right() <= bar.left() && at.top() < bar.bottom() && bar.top() < at.bottom(), "{said}: on one line, the bar after the label: {at:?} {bar:?}");
                assert!(f32::from(line.size.height) <= f32::from(at.size.height) + 0.5, "{said}: one line high: {line:?} {at:?}");
                assert!(bar.right() <= row.right(), "{said}: inside the popover's row");
                bars.push(bar);
                seen.push((p.logo.clone(), w.label.clone(), said));
            }
        }
        assert!(bars.iter().all(|b| b.left() == bars[0].left() && b.right() == bars[0].right()), "one grid: every bar on one pair of edges: {bars:?}");
        let says = |logo: &str, core: &str| seen.iter().find(|(l, c, _)| l == logo && c == core).map(|(_, _, s)| s.clone());
        assert_eq!(says("antigravity", "Gemini | 5-hour").as_deref(), Some("5-hour"), "control: the core's Gemini labels are in the fixture");
        assert_eq!(says("antigravity", "Gemini | Weekly").as_deref(), Some("Weekly"));
        assert_eq!(says("antigravity", "Monthly credit limit").as_deref(), Some("Credits"));
        assert_eq!(says("claude", "Weekly | Fable").as_deref(), Some("Weekly | Fable"), "a model the head does not name stays");
        assert_eq!(popover_label("antigravity", "Gemini Argon \u{b7} Weekly"), "Argon | Weekly", "the core's own labels, never a middle dot");
        assert_eq!(popover_label("antigravity", "Claude & GPT (shared) \u{b7} Quota"), "Shared | Quota");
        assert_eq!(popover_label("claude", "Weekly \u{b7} Opus"), "Weekly | Opus");
        assert_eq!(popover_label("antigravity", "Gemini"), "Gemini", "nothing left: the label as given");
    }

    /// Max, Nov 30 00:41 ("There should be a button... click refresh"): the popover's head holds a refresh at its top
    /// right. A press reads every provider's limits again, once while one runs; while it runs the button turns (the
    /// kit's loading ring, a wait the person started); when it is done the rows show the new numbers. Home > Usage's
    /// refresh is the same one.
    #[gpui::test]
    fn refresh_reads_every_limit_again_and_turns_until_done(cx: &mut gpui::TestAppContext) {
        let now = now_ms();
        let before = vec![read("acc_claude_work", Some("Max 20x"), vec![window("session", 38.0, Some(now + 2 * 3_600_000))])];
        let after = vec![read("acc_claude_work", Some("Max 20x"), vec![window("session", 64.0, Some(now + 2 * 3_600_000))])];
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let n = calls.clone();
        cx.update(|cx| {
            set_fake_windows(before, cx);
            set_read_again(
                move |cx| {
                    n.set(n.get() + 1);
                    let (wait, after) = (cx.background_executor().timer(std::time::Duration::from_secs(5)), after.clone());
                    cx.spawn(async move |cx| {
                        wait.await;
                        let _ = cx.update(|cx| set_fake_windows(after, cx));
                    })
                },
                cx,
            )
        });
        let (_nova, cx) = opened(cx);
        let (head, button) = (cx.debug_bounds("usage-corner-head").expect("the popover's head"), cx.debug_bounds("usage-corner-refresh").expect("its refresh"));
        let first = cx.debug_bounds("usage-row-acc_claude_work").unwrap();
        assert!(button.bottom() <= first.top() + gpui::px(0.5) && (f32::from(head.right() - button.right())).abs() <= 0.5, "at the head's top right: {button:?} {head:?}");
        assert!(cx.debug_bounds("usage-pct-acc_claude_work-session:38%").is_some(), "the numbers before");
        cx.simulate_click(button.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert_eq!(calls.get(), 1, "a press reads the limits again");
        assert!(cx.debug_bounds("usage-corner-refresh-busy").is_some() && cx.debug_bounds("loading-ring").is_some(), "it turns while it runs");
        assert!(cx.debug_bounds("usage-corner-refresh").is_none(), "no second press while it runs");
        cx.update(|_, cx| refresh_limits(cx));
        assert_eq!(calls.get(), 1, "one at a time");
        cx.executor().advance_clock(std::time::Duration::from_secs(6));
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds("usage-pct-acc_claude_work-session:64%").is_some(), "the rows show the new numbers");
        assert!(cx.debug_bounds("usage-corner-refresh-busy").is_none() && cx.debug_bounds("usage-corner-refresh").is_some(), "done: it stops");
        assert_eq!(overlays_open(cx).as_deref(), Some(POPOVER), "the popover stays open");
        // Home > Usage: the same refresh.
        cx.update(|w, cx| overlays::close(w, cx));
        cx.update(|w, cx| open_limits(w, cx));
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let page = cx.debug_bounds("usage-refresh").expect("Usage's refresh");
        cx.simulate_click(page.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert_eq!(calls.get(), 2, "Usage's press reads them again too");
        assert!(cx.debug_bounds("usage-refresh-busy").is_some(), "and turns there");
        cx.executor().advance_clock(std::time::Duration::from_secs(6));
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds("usage-refresh-busy").is_none() && cx.debug_bounds("usage-refresh").is_some(), "done there too");
    }

    /// Coordinator on pop4: the popover said used (Claude's session 71%) and Usage said left (29%), its bar filling the
    /// other way: one number with two meanings a click apart. Both say used: for a window, the popover's percent is the
    /// page's, and both bars fill the same share.
    #[gpui::test]
    fn the_popover_and_usage_say_the_same_share_used_and_fill_alike(cx: &mut gpui::TestAppContext) {
        let (_nova, cx) = opened(cx);
        let frac = |cx: &mut gpui::VisualTestContext, fill: &str, bar: &str| {
            let (f, b) = (cx.debug_bounds(Box::leak(fill.to_string().into_boxed_str())).unwrap(), cx.debug_bounds(Box::leak(bar.to_string().into_boxed_str())).unwrap());
            f32::from(f.size.width) / f32::from(b.size.width)
        };
        let words = said(cx);
        assert!(words.iter().any(|w| w == "71%"), "control: Claude's session is 71% used: {words:?}");
        assert!(cx.debug_bounds("usage-pct-acc_claude_work-session:71%").is_some());
        let popover = frac(cx, "usage-tone-acc_claude_work-session:ink", "usage-bar-acc_claude_work-session");
        cx.update(|w, cx| open_limits(w, cx));
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.debug_bounds("limits-used-acc_claude_work-session:71%").is_some(), "Usage says the same 71%");
        let page = frac(cx, "limits-fill-acc_claude_work-session", "limits-bar-acc_claude_work-session");
        assert!((popover - 0.71).abs() <= 0.01 && (page - popover).abs() <= 0.01, "both bars fill the share used: popover {popover}, page {page}");
    }

    fn overlays_open(cx: &mut gpui::VisualTestContext) -> Option<String> {
        cx.update(|_, cx| overlays::open_id(cx).map(|s| s.to_string()))
    }

    /// Coordinator on pill3: the pill led with Antigravity and the popover with Claude Code. Both go nearest the limit
    /// first: the popover's rows top to bottom are the pill's rings left to right, then those it counts.
    #[gpui::test]
    fn the_popover_lists_providers_in_the_pills_order(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::NewThread, nova_shell::Chrome::Mac));
        cx.run_until_parked();
        cx.update(|w, cx| open(Rect { x: 20., y: 600., w: 176., h: 40. }, w, cx));
        cx.run_until_parked();
        cx.update(|w, cx| w.draw(cx).clear(cx));
        let all = cx.debug_selectors();
        let mut rings: Vec<(f32, String)> = all.iter().filter_map(|(s, b)| s.strip_prefix("sb-usage-mark-").map(|l| (f32::from(b.left()), l.to_string()))).collect();
        nova_data::sequence_core::sort::by(&mut rings, &|a, b| a.0.total_cmp(&b.0));
        let rings: Vec<String> = rings.into_iter().map(|r| r.1).collect();
        let list = sample_providers();
        let logo_of = |id: &str| list.iter().find(|p| p.id == id).map(|p| p.logo.clone()).unwrap_or_default();
        let mut rows: Vec<(f32, String)> = all.iter().filter_map(|(s, b)| s.strip_prefix("usage-row-").map(|id| (f32::from(b.top()), logo_of(id)))).collect();
        nova_data::sequence_core::sort::by(&mut rows, &|a, b| a.0.total_cmp(&b.0));
        let rows: Vec<String> = rows.into_iter().map(|r| r.1).collect();
        assert_eq!(rings, ["antigravity", "claude", "codex"], "control: the pill, nearest the limit first");
        assert_eq!(rows[..rings.len()], rings[..], "the popover's rows in the pill's order");
        assert_eq!(rows, ["antigravity", "claude", "codex", "cursor"], "then the one it counts");
    }
}
