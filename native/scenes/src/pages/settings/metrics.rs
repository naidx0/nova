//! The workspace's runs (docs/PRODUCT.md "Metrics"), on Settings, Usage: over the last 30 days, how many runs, how many
//! finished, approvals still waiting and refusals and how fast a run answers, then the same per member and per Pilot.
//! No cost: it is not relevant to the person or the users.
//! Reads `Api::workspace_metrics` and `Api::workspace_contract_metrics` (rows the machine already holds, no network);
//! the sample draws three members and two Pilots. It was unclear what it meant and how to get there: this was a page
//! of its own, reached only from the "…" beside the person's name, and its spend repeated
//! Usage's; it is Usage's lower half now, and the old route opens Usage.

use gpui::{div, AnyElement, App, Div, InteractiveElement, IntoElement, ParentElement, Styled};
use nova_data::sequence_core::workspace_metrics::{Completion, ContractMetrics, CostPerRun, FirstEventMs, MetricsRow, WorkspaceMetrics};
use nova_kit::controls::pill_tag;
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_2, sp_5, sp_7};
use nova_kit::{u, ActiveTheme};

use super::real::ME;
use super::ui::{row, open_section, DETAIL_X, ROW_PAD};

/// The window the page reads.
pub const WINDOW_DAYS: i64 = 30;
/// [`WINDOW_DAYS`] as a section says it (one member on Team).
pub const WINDOW_WORDS: &str = "Last 30 days";

/// Each number's name on the page, by its id: plain words, no jargon ("Approvals held" read as a back-end term).
pub const STAT_NAMES: [(&str, &str); 4] = [("runs", "Runs"), ("done", "Finished"), ("held", "Waiting for approval"), ("first", "First reply")];

/// The name of the number `id` ([`STAT_NAMES`]).
fn stat_name(id: &str) -> &'static str {
    STAT_NAMES.iter().find(|(k, _)| *k == id).map_or("", |(_, n)| *n)
}

/// A row's runs still waiting for someone's approval, as its tag says it: "1 waiting".
pub fn waiting_words(held: i64) -> String {
    format!("{held} waiting")
}

/// A row's runs in words: "No runs", or the runs then done, failed and refused, with commas between.
pub fn runs_words(r: &MetricsRow) -> String {
    if r.runs == 0 && r.refusals == 0 {
        return "No runs".into();
    }
    let mut out = vec![if r.runs == 1 { "1 run".to_string() } else { format!("{} runs", r.runs) }];
    if r.completed > 0 {
        out.push(format!("{} done", r.completed));
    }
    if r.failed > 0 {
        out.push(format!("{} failed", r.failed));
    }
    if r.refusals > 0 {
        out.push(format!("{} refused", r.refusals));
    }
    out.join(", ")
}

/// A member's runs and tokens on Team: "18 runs, 1.8M tokens", "1 run", "No runs". Tokens in Usage's words, and only
/// when there are some.
pub fn runs_tokens_words(r: &MetricsRow) -> String {
    let runs = match r.runs {
        0 => "No runs".to_string(),
        1 => "1 run".to_string(),
        n => format!("{n} runs"),
    };
    match r.tokens {
        n if n > 0 => format!("{runs}, {} tokens", super::real::tokens_word(n as u64)),
        _ => runs,
    }
}

/// Runs that finished done, as a share of all runs: "86%", or "–" with none.
pub fn completion(r: &MetricsRow) -> String {
    match r.runs {
        0 => "–".into(),
        n => format!("{}%", (r.completed as f64 * 100.0 / n as f64).round() as i64),
    }
}

#[allow(clippy::too_many_arguments)]
fn line(id: &str, label: &str, spend_usd: f64, runs: i64, completed: i64, failed: i64, held: i64, refusals: i64) -> MetricsRow {
    MetricsRow { id: id.into(), label: label.into(), spend_micro_usd: (spend_usd * 1_000_000.0) as i64, tokens: 0, runs, completed, failed, approvals_held: held, refusals }
}

/// The sample: Ana runs most, Cy has none yet; Shipper and Scout ran for them.
pub fn sample() -> WorkspaceMetrics {
    let tokens = |mut r: MetricsRow, n: i64| {
        r.tokens = n;
        r
    };
    let members = vec![tokens(line("ana", "Ana Ruiz", 41.20, 18, 15, 2, 1, 0), 1_840_000), tokens(line(ME, "You", 12.40, 9, 8, 0, 1, 1), 620_000), line("cy", "Cy Okafor", 0.0, 0, 0, 0, 0, 0)];
    let pilots = vec![line("atlas", "Shipper", 38.60, 16, 14, 1, 2, 1), line("scout", "Scout", 9.80, 6, 5, 1, 0, 0)];
    let sum = |f: fn(&MetricsRow) -> i64| members.iter().map(f).sum::<i64>();
    let totals = MetricsRow {
        id: String::new(),
        label: "Total".into(),
        spend_micro_usd: sum(|r| r.spend_micro_usd),
        tokens: sum(|r| r.tokens),
        runs: sum(|r| r.runs),
        completed: sum(|r| r.completed),
        failed: sum(|r| r.failed),
        approvals_held: sum(|r| r.approvals_held),
        refusals: sum(|r| r.refusals),
    };
    WorkspaceMetrics { window_start: 0, window_end: 0, members, pilots, totals, unattributed_tokens: 0 }
}

/// A stat at its narrowest: "Waiting for approval" whole at the caption size.
const STAT_MIN_W: f32 = 132.0;

fn stat(id: &'static str, value: String, cx: &App) -> Div {
    let t = cx.theme();
    let name = stat_name(id);
    div()
        .debug_selector(move || format!("metrics-stat-{id}"))
        .flex_1()
        .min_w(u(STAT_MIN_W))
        .flex()
        .flex_col()
        .gap(u(sp_2))
        .child(label(name, Role::CAPTION, t.text3))
        .child(label(value, Role::STAT, t.text1).whitespace_nowrap())
}

fn rows(title: &'static str, kind: &'static str, lines: &[MetricsRow], cx: &App) -> Div {
    let mut s = open_section(title, None, cx).debug_selector(move || format!("metrics-{kind}s"));
    let n = lines.len();
    for (i, r) in lines.iter().enumerate() {
        let mut l = row(gpui::ElementId::Name(format!("metrics-{kind}-{}", r.id).into()), r.label.clone()).flush().detail_at(DETAIL_X, runs_words(r)).height(ROW_H).last(i + 1 == n);
        if r.approvals_held > 0 {
            let id = format!("metrics-{kind}-{}-held", r.id);
            l = l.right(div().debug_selector(move || id).flex_none().child(pill_tag(waiting_words(r.approvals_held), None, cx)));
        }
        s = s.child(l);
    }
    s
}

/// The median wait for the first reply: "0.8 s", "14 s", "2 min", or a dash with no ended run.
pub fn first_words(c: &ContractMetrics) -> String {
    match c.first_event_ms.median {
        None => "–".into(),
        Some(ms) if ms < 10_000 => format!("{:.1} s", ms.max(0) as f64 / 1000.0),
        Some(ms) if ms < 60_000 => format!("{} s", (ms as f64 / 1000.0).round() as i64),
        Some(ms) => format!("{} min", (ms as f64 / 60_000.0).round() as i64),
    }
}

/// The sample's runs: 42 cents and under two seconds at the median.
pub fn sample_contract() -> ContractMetrics {
    ContractMetrics {
        cost_per_run: CostPerRun { median: Some(0.42), p90: Some(1.9), total: 53.6, unpriced_runs: 0, cache_hit: Some(0.64) },
        completion: Completion { rate: Some(0.85), n: 27 },
        first_event_ms: FirstEventMs { median: Some(1_800), p90: Some(6_400) },
    }
}

/// A member's or a Pilot's row: one line with room, its runs in the column every Settings list shares.
pub const ROW_H: f32 = 52.0;

/// Usage's lower half for metrics `m`: the runs over the window (with how fast a run answers, when the read gave
/// `per_run`), then the members, then the Pilots that ran. No spend and no cost of a run.
pub fn parts(m: &WorkspaceMetrics, per_run: Option<&ContractMetrics>, cx: &App) -> Vec<AnyElement> {
    let tot = &m.totals;
    // The stats wrap two by two in a narrow column (Usage reflows at the narrowest window).
    let line = |stats: Vec<Div>| div().debug_selector(|| "metrics-line".into()).px(u(ROW_PAD)).py(u(sp_7)).flex().flex_wrap().gap(u(sp_5)).children(stats);
    // One line of four; the first reply joins it when the read gave it. Cache hits are Usage's own number above.
    let mut stats = vec![stat("runs", tot.runs.to_string(), cx), stat("done", completion(tot), cx), stat("held", tot.approvals_held.to_string(), cx)];
    if let Some(c) = per_run {
        stats.push(stat("first", first_words(c), cx));
    }
    let summary = open_section("Runs", None, cx).debug_selector(|| "metrics-summary".into()).child(line(stats));
    let mut out = vec![summary.into_any_element(), rows("By person", "member", &m.members, cx).into_any_element()];
    if !m.pilots.is_empty() {
        out.push(rows("By Pilot", "pilot", &m.pilots, cx).into_any_element());
    }
    out
}

/// The current workspace's metrics over the last [`WINDOW_DAYS`] ([`load_for`]).
pub fn load(cx: &mut App) -> Option<(WorkspaceMetrics, Option<ContractMetrics>)> {
    match nova_data::api(cx) {
        None => load_for("", cx),
        Some(_) => {
            let ws = super::team::workspace_id("", cx)?;
            load_for(&ws, cx)
        }
    }
}

/// Workspace `ws`'s metrics over the last [`WINDOW_DAYS`], with the per-run medians when the read gives them: the
/// sample without a back end; `None` for one the person is not in. Cached briefly per `(api, ws)` so hovering or
/// gliding inside Settings > Usage or Team does not re-run SQLite percentile aggregations every frame.
pub fn load_for(ws: &str, cx: &mut App) -> Option<(WorkspaceMetrics, Option<ContractMetrics>)> {
    match nova_data::api(cx) {
        None => Some((sample(), Some(sample_contract()))),
        Some(api) => {
            use std::time::{Duration, Instant};
            type Cached = (usize, String, Instant, Option<(WorkspaceMetrics, Option<ContractMetrics>)>);
            thread_local! {
                static CACHE: std::cell::RefCell<Option<Cached>> = const { std::cell::RefCell::new(None) };
            }
            let ws = ws.to_string();
            let ptr = std::sync::Arc::as_ptr(&api) as usize;
            if let Some(hit) = CACHE.with(|c| {
                c.borrow()
                    .as_ref()
                    .filter(|(p, w, at, _)| *p == ptr && *w == ws && at.elapsed() < Duration::from_secs(5))
                    .map(|(_, _, _, v)| v.clone())
            }) {
                return hit;
            }
            let val = api.workspace_metrics(ws.clone(), ME.into(), WINDOW_DAYS * 86_400).ok().map(|m| {
                (m, api.workspace_contract_metrics(ws.clone(), ME.into(), WINDOW_DAYS * 86_400).ok())
            });
            CACHE.with(|c| *c.borrow_mut() = Some((ptr, ws, Instant::now(), val.clone())));
            val
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use nova_shell::{Chrome, Route};

    /// The window's words name the window the reads use.
    #[test]
    fn the_window_words_name_the_window() {
        assert_eq!(WINDOW_WORDS, format!("Last {WINDOW_DAYS} days"));
    }

    /// Team's line for a member: their runs, then their tokens in Usage's words when there are any.
    #[test]
    fn team_words_say_runs_and_tokens() {
        let mut r = line("a", "A", 0.0, 18, 15, 2, 1, 0);
        r.tokens = 1_840_000;
        assert_eq!(runs_tokens_words(&r), "18 runs, 1.8M tokens");
        assert_eq!(runs_tokens_words(&line("b", "B", 0.0, 1, 1, 0, 0, 0)), "1 run", "no tokens, no tokens word");
        assert_eq!(runs_tokens_words(&line("c", "C", 0.0, 0, 0, 0, 0, 0)), "No runs");
    }

    #[test]
    fn words_read_the_row() {
        let r = line("a", "A", 0.0, 7, 6, 1, 0, 2);
        // Contract change: the words are joined by commas. The brand's copy rules keep the middle dot (U+00B7) out of
        // the app, and this row still used it.
        assert_eq!(runs_words(&r), "7 runs, 6 done, 1 failed, 2 refused");
        assert_eq!(runs_words(&line("b", "B", 0.0, 1, 0, 0, 0, 0)), "1 run");
        assert_eq!(runs_words(&line("c", "C", 0.0, 0, 0, 0, 0, 0)), "No runs");
        assert_eq!(completion(&r), "86%");
        assert_eq!(completion(&line("c", "C", 0.0, 0, 0, 0, 0, 0)), "–");
        let s = sample();
        assert_eq!(s.totals.runs, s.members.iter().map(|m| m.runs).sum::<i64>(), "the sample's totals sum its members");
    }

    /// Metrics explains itself plainly. Every number has a plain name; nothing reads "held" or
    /// "Approvals held". Contract change: spend and cache hits are Usage's own numbers above, so the runs
    /// section does not repeat them, and the page's opening line went with the page.
    #[test]
    fn every_number_has_a_plain_name() {
        let names: Vec<&str> = STAT_NAMES.iter().map(|(_, n)| *n).collect();
        // Contract change (cost is not relevant to the person or the users; was with "Cost of a run").
        assert_eq!(names, ["Runs", "Finished", "Waiting for approval", "First reply"]);
        assert_eq!(waiting_words(2), "2 waiting");
        assert!(names.iter().all(|n| !n.contains("held") && !n.contains('\u{b7}')));
    }

    /// How fast a run answers, in words; a dash where no ended run gives a number. Contract change (cost is not
    /// relevant to the person or the users; was with what a run costs).
    #[test]
    fn the_per_run_words_read_the_medians() {
        let c = sample_contract();
        assert_eq!(first_words(&c), "1.8 s");
        let at = |ms| first_words(&ContractMetrics { first_event_ms: FirstEventMs { median: Some(ms), p90: None }, ..sample_contract() });
        assert_eq!((at(400).as_str(), at(14_400).as_str(), at(125_000).as_str()), ("0.4 s", "14 s", "2 min"));
        let none = ContractMetrics {
            cost_per_run: CostPerRun { median: None, p90: None, total: 0.0, unpriced_runs: 0, cache_hit: None },
            completion: Completion { rate: None, n: 0 },
            first_event_ms: FirstEventMs { median: None, p90: None },
        };
        assert_eq!(first_words(&none), "–");
    }

    /// On the person's data Settings, Usage reads the workspace's runs: the runs line, a row per member (contract
    /// change: cost is not relevant to the person or the users; was with its spend), no Pilots table while none ran.
    /// Contract change (it was unclear what it meant and how to get there): this was the Metrics page, reached only
    /// from the "…" beside the person's
    /// name; it is Usage's lower half, and the old route opens Usage.
    #[gpui::test]
    fn usage_reads_the_workspace_runs_and_the_old_route_opens_it(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("metrics-usage");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mine = api.workspaces_create("Mine".into(), ME.into()).unwrap().id;
        let want = api.workspace_metrics(mine, ME.into(), WINDOW_DAYS * 86_400).unwrap();
        assert!(!want.members.is_empty(), "control: the workspace has a member");

        assert_eq!(Route::Page("metrics".into()).moved(), Some(Route::SettingsPage("usage".into())), "the old route opens Usage");
        assert_eq!(Route::SettingsPage("metrics/x".into()).moved(), Some(Route::SettingsPage("usage".into())));
        assert!(!nova_shell::sidebar::is_page("metrics"), "Metrics is no page of its own");

        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("usage".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(900.)));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("metrics-summary").is_some(), "the runs draw on Usage");
        for (k, _) in STAT_NAMES {
            let sel = format!("metrics-stat-{k}");
            assert!(vcx.debug_bounds(sel.clone().leak()).is_some(), "the {k} stat draws");
        }
        for k in ["spend", "cache", "cost"] {
            assert!(vcx.debug_bounds(format!("metrics-stat-{k}").leak()).is_none(), "no {k} stat here");
        }
        for m in &want.members {
            let (row, spend) = (format!("metrics-member-{}", m.id), format!("metrics-member-{}-spend", m.id));
            assert!(vcx.debug_bounds(row.clone().leak()).is_some(), "member {} has a row", m.id);
            assert!(vcx.debug_bounds(spend.clone().leak()).is_none(), "with no spend");
        }
        assert!(vcx.debug_bounds("metrics-pilots").is_none(), "no Pilots table while none ran");
    }
}
