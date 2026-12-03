//! 621 Usage (stats, the tokens chart, top coding apps, then the workspace's runs by person and by Pilot, suggestions), 623
//! Privacy and security, 624
//! Advanced (runtime, developer with the way into Providers, reset).
//!
//! 623's row descriptions are left out: the owner's rules forbid explainer microcopy (SCREENS 623
//! disagreement), so its rows are plain settings rows.

use gpui::prelude::FluentBuilder;
use gpui::{div, point, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{Button, ButtonKind, Toggle};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_2, sp_4, sp_8};

use super::data::SUGGESTIONS;
use super::go;
use super::state::{ui, update};
use super::ui::{app_setting, app_switch, column, gap, glyph, line, meta, row, open_section};
use crate::pages::home::platform::{biometric, this_device_lower};

/// Usage's lower half: the workspace's runs, then by person and by Pilot (Metrics was a page of
/// its own that nobody could find; it is part of Usage now). Nothing while there is no workspace to count.
fn runs_parts(cx: &mut App) -> Vec<gpui::AnyElement> {
    match super::metrics::load(cx) {
        Some((m, per_run)) => super::metrics::parts(&m, per_run.as_ref(), cx),
        None => vec![],
    }
}

/// The page's column: `first` at the top, then each of `rest` a card's gap below the one before.
fn stacked(first: Option<gpui::AnyElement>, rest: Vec<gpui::AnyElement>, cx: &mut App) -> Div {
    let mut parts = first.into_iter().chain(rest);
    let col = column("Usage", None, cx);
    let Some(lead) = parts.next() else { return col };
    parts.fold(col.child(super::ui::lead(lead)), |c, p| c.child(gap(super::ui::CARD_GAP, p)))
}

/// 621 on the person's data: `usage.db`'s last 30 days, its top coding apps (usage is counted per app, not per Pilot),
/// then the workspace's runs.
/// R10j: how Usage's breakdown reads: the grouping (of [`super::real::DIMS`]) and the sorted column of [`USE_COLS`]
/// (falling when the flag is set), newest first to start; its range is the page's one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UseTable {
    pub dim: usize,
    pub sort: (usize, bool),
}

impl Default for UseTable {
    fn default() -> Self {
        UseTable { dim: 0, sort: (2, true) }
    }
}

impl gpui::Global for UseTable {}

/// The breakdown's columns: where each starts in the card, as a share of the row (at the narrowest Settings,
/// the last columns fell off the card at 420 and 520), and its head; Name keeps the row's 16 inset and the last (1.0)
/// ends at it, so it holds whole at any width. No Cost: it is not relevant to the person or the users.
pub const USE_COLS: [(f32, &str); 3] = [(0., "Name"), (0.5, "Tokens"), (1., "Last used")];

/// Settings > Usage's stat cards, in order (no Spend; no Models card, the table under the chart lists them).
/// A Runs card said 2,314 over the Runs section's 27, both "Last 30 days": Runs is the Runs
/// section's alone here; Home's Usage, with no Runs section, keeps its Runs card.
pub const STATS: [&str; 1] = ["Tokens"];

/// The sample's breakdown (scenes and tests): three models, two agents, two projects over the last days.
pub fn sample_breakdown(now: i64) -> super::real::Breakdown {
    let h = 3_600_000;
    let e = |m: &str, a: &str, p: &str, ago: i64, tokens: u64| (m.to_string(), a.to_string(), p.to_string(), now - ago * h, tokens);
    super::real::Breakdown::of(
        &[
            e("Sonnet 5.5", "Claude Code", "website", 1, 412_000),
            e("GPT-6 Luna", "Codex", "mobile-app", 5, 268_000),
            e("Sonnet 5.5", "Claude Code", "mobile-app", 30, 190_000),
            e("Grok 4", "Grok Build", "website", 80, 96_000),
            e("GPT-6 Luna", "Codex", "website", 400, 820_000),
            e("Opus 4.5", "Claude Code", "website", 1200, 150_000),
        ],
        now,
    )
}

/// The breakdown with its By model rows for the page's range taken from the chart's own series (one range,
/// totals that agree); a model keeps when it was last used from the breakdown.
fn aligned(b: &super::real::Breakdown, home: &crate::pages::home::HomeState) -> super::real::Breakdown {
    let mut b = b.clone();
    let range = home.range.index();
    let models = &home.spend().models;
    if models.is_empty() {
        return b;
    }
    let last = |name: &str| b.rows.iter().flat_map(|r| r.first()).flatten().filter(|r| r.name.as_ref() == name).map(|r| r.last).max().unwrap_or(0);
    let rows: Vec<super::real::UseRow> = models.iter().map(|m| super::real::UseRow { name: m.model.clone(), tokens: m.tokens, last: last(&m.model) }).collect();
    if let Some(slot) = b.rows.get_mut(range).and_then(|r| r.get_mut(0)) {
        *slot = rows;
    }
    b
}

/// A breakdown row's Last used: how long ago, or nothing for a model the breakdown never saw (a chart model
/// with no event read "20786d ago").
fn last_word(last: i64, now: i64) -> String {
    if last > 0 { nova_kit::platform::ago(((now - last).max(0) / 60_000) as u32) } else { String::new() }
}

/// A stat card at its narrowest: four side by side on a wide page, two by two on the narrowest (bunched together,
/// the stats read oddly).
pub(crate) const STAT_MIN_W: f32 = 148.;
/// Between the stat cards, and between their row and the chart's card (shadcn's dashboard).
pub(crate) const STAT_GAP: f32 = 12.;
pub(crate) const CHART_GAP: f32 = 16.;

/// Usage's head, as Home draws it (the Spend card said $54 over a chart's $344 for the same 30 days, under three
/// range controls; it was bunched together; and cost is not relevant to the person or the users): the period and
/// the one range, the range's tokens (what the chart draws)
/// and runs each in its own card, then Usage's chart in its own card, all one series.
pub(crate) fn usage_head(home: &crate::pages::home::HomeState, cx: &mut App) -> Div {
    stat_head(home, true, cx)
}

/// [`usage_head`], with the Runs card or without it (Settings, where the Runs section counts the runs).
fn stat_head(home: &crate::pages::home::HomeState, runs_card: bool, cx: &mut App) -> Div {
    use crate::pages::home::data::{grouped, tokens, Range};
    let t = cx.theme().clone();
    let series = home.spend();
    let runs: u32 = series.models.iter().map(|m| m.runs).sum();
    let (panel, used) = crate::pages::home::usage::tokens_panel(home, cx);
    let mut figures: Vec<(&str, String, String)> = vec![(STATS[0], tokens(used), format!("usage-stat-tokens:{used}"))];
    if runs_card {
        figures.push(("Runs", grouped(runs as u64), format!("usage-stat-runs:{}", grouped(runs as u64))));
    }
    let surface = |cx: &App| nova_kit::controls::card(cx).bg(super::ui::group_fill(&t)).border_color(super::ui::section_border(&t));
    let mut stats = div().debug_selector(|| "usage-stats".into()).flex().flex_wrap().gap(u(STAT_GAP));
    for (i, (name, value, sel)) in figures.into_iter().enumerate() {
        let vsel = format!("usage-stat-value-{i}");
        stats = stats.child(
            surface(cx)
                .debug_selector(move || sel)
                .flex_grow(1.)
                .flex_basis(u(STAT_MIN_W))
                .min_w(u(STAT_MIN_W))
                .px(u(16.))
                .py(u(14.))
                .flex()
                .flex_col()
                .gap(u(6.))
                .child(div().debug_selector(move || format!("usage-stat-{i}")).child(meta(name, cx)))
                .child(
                    nova_kit::typeface::figures(value, Role { size: 24.0, ..Role::NAME }, t.text1)
                        .min_w_0()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .debug_selector(move || vsel),
                ),
        );
    }
    let range = nova_kit::controls::Segmented::view("usage-range", Range::ALL.map(Range::word), home.range.index())
        .on_change(|i, window, cx| crate::pages::home::update(window, cx, |s| s.range = Range::ALL[i]));
    let period = match home.range {
        Range::Week => "Last 7 days",
        Range::Month => "Last 30 days",
        Range::Quarter => "Last 90 days",
    };
    // The range drops under the period when the two don't fit one line (Large text in Settings' 343 column at 720).
    let head = div()
        .debug_selector(|| "usage-head".into())
        .min_h(u(super::ui::SECTION_HEAD_H_CONTROLS))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x(u(12.))
        .gap_y(u(sp_2))
        .child(label(period, super::ui::SECTION_TITLE, t.text3).min_w_0())
        .child(div().debug_selector(|| "usage-range".into()).child(range));
    let chart = surface(cx).debug_selector(|| "usage-chart-card".into()).pt(u(sp_8)).child(panel);
    div().flex().flex_col().gap(u(STAT_GAP)).child(head).child(stats).child(chart.mt(u(CHART_GAP - STAT_GAP)))
}

/// The breakdown Usage lists under its chart, on Home and here: the person's, as Settings' usage view reads it, or the
/// sample's.
pub(crate) fn usage_breakdown(home: &crate::pages::home::HomeState, cx: &mut App) -> super::real::Breakdown {
    if !home.real {
        return sample_breakdown(nova_data::now_ms());
    }
    if ui(cx).real.is_none() {
        return super::real::Breakdown::default();
    }
    super::state::ensure(cx);
    cx.global_mut::<super::state::Ui>().usage().map(|v| v.breakdown).unwrap_or_default()
}

/// R10j: what each model, agent or project used over the picked range: Name, Tokens, Last used; a head sorts. Its
/// figures are tabular, in the one muted ink, never bold (402's Tokens column was loud).
pub(crate) fn breakdown_section(b: &super::real::Breakdown, home: &crate::pages::home::HomeState, cx: &mut App) -> Div {
    use super::real::DIMS;
    let b = &aligned(b, home);
    let range = home.range.index();
    let t = cx.theme().clone();
    let v = cx.try_global::<UseTable>().copied().unwrap_or_default();
    let now = nova_data::now_ms();
    let set = |f: fn(&mut UseTable, usize), i: usize, w: &mut Window, cx: &mut App| {
        let mut v = cx.try_global::<UseTable>().copied().unwrap_or_default();
        f(&mut v, i);
        cx.set_global(v);
        w.refresh();
    };
    let dim = nova_kit::controls::Segmented::view("usage-dim", DIMS, v.dim).on_change(move |i, w, cx| set(|v, i| v.dim = i, i, w, cx));
    let controls = div().flex().items_center().gap(u(sp_4)).child(div().debug_selector(|| "usage-dim".into()).child(dim));
    let at = |x: f32| {
        let d = div().absolute().top_0().h_full().flex().items_center();
        if x == 0. {
            d.left(u(16.))
        } else if x >= 1. {
            d.right(u(16.))
        } else {
            d.left(gpui::relative(x))
        }
    };
    let mut head = div().relative().h(u(super::ui::SECTION_HEAD_H_CONTROLS)).border_b(u(1.)).border_color(t.hairline);
    for (col, (x, name)) in USE_COLS.into_iter().enumerate() {
        let on = (v.sort.0 == col).then_some(v.sort.1);
        let sel = match on {
            Some(true) => format!("usage-head-{col}-desc"),
            Some(false) => format!("usage-head-{col}-asc"),
            None => format!("usage-head-{col}"),
        };
        let ink = if on.is_some() { t.text1 } else { t.text3 };
        head = head.child(
            at(x).child(
                div()
                    .id(ElementId::Name(format!("usage-head-{col}").into()))
                    .debug_selector(move || sel)
                    .flex()
                    .items_center()
                    .gap(u(4.))
                    .cursor_pointer()
                    .on_click(move |_, w, cx| {
                        let mut v = cx.try_global::<UseTable>().copied().unwrap_or_default();
                        // A new column starts with its natural order: names rising, numbers and times falling.
                        v.sort = if v.sort.0 == col { (col, !v.sort.1) } else { (col, col != 0) };
                        cx.set_global(v);
                        w.refresh();
                    })
                    .child(label(name, Role::META, ink))
                    .children(on.map(|desc| icon(if desc { "chevron-down" } else { "chevron-up" }, 12., ink))),
            ),
        );
    }
    let rows = b.sorted(range, v.dim, v.sort.0, v.sort.1);
    let mut card = open_section(format!("By {}", DIMS[v.dim].to_lowercase()), Some(controls.into_any_element()), cx).child(head);
    if rows.is_empty() {
        card = card.child(div().debug_selector(|| "usage-rows-none".into()).h(u(super::ui::ADD_ROW_H)).px(u(super::ui::ROW_PAD)).flex().items_center().child(meta("Nothing used in this range", cx)));
    }
    let n = rows.len();
    for (i, r) in rows.into_iter().enumerate() {
        let ago = last_word(r.last, now);
        let sel = format!("usage-row-{i}");
        card = card.child(
            div()
                .debug_selector(move || sel)
                .relative()
                .h(u(super::ui::ADD_ROW_H))
                .when(i + 1 < n, |d| d.border_b(u(1.)).border_color(t.hairline))
                .child(at(USE_COLS[0].0).child(label(r.name.clone(), Role::BODY, t.text1)))
                .child(at(USE_COLS[1].0).child(nova_kit::typeface::figures(super::real::tokens_word(r.tokens), Role::META, t.text3)))
                .child(at(USE_COLS[2].0).child(nova_kit::typeface::figures(ago, Role::META, t.text3))),
        );
    }
    card
}

fn real_usage(view: Option<super::real::UsageView>, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let Some(v) = view else {
        let runs = runs_parts(cx);
        if !runs.is_empty() {
            return stacked(None, runs, cx);
        }
        // Nothing used yet: the page's title alone (no empty-state filler).
        return column("Usage", None, cx);
    };
    let home = crate::pages::home::usage::usage_state(cx);
    let last30 = stat_head(&home, false, cx);
    let mut top = open_section("Top coding apps", None, cx);
    let n = v.top.len();
    for (i, (b, name, amount, share)) in v.top.into_iter().enumerate() {
        let bar = div().w(u(160.)).h(u(3.)).rounded(u(nova_kit::units::radius::PILL)).bg(t.fill).child(div().w(u(160. * share)).h_full().rounded(u(nova_kit::units::radius::PILL)).bg(t.text1));
        top = top.child(
            row(ElementId::Name(format!("top-{i}").into()), name).flush()
                .lead(super::ui::brand(b, 16., cx), 15., 50.)
                .role(Role::BODY)
                .col(170., bar)
                .right(meta(amount, cx))
                .last(i + 1 == n),
        );
    }
    let mut rest = Vec::new();
    if n > 0 {
        rest.push(top.into_any_element());
    }
    rest.push(breakdown_section(&v.breakdown, &home, cx).into_any_element());
    rest.extend(runs_parts(cx));
    stacked(Some(last30.into_any_element()), rest, cx)
}

pub fn usage(_window: &mut Window, cx: &mut App) -> Div {
    if ui(cx).real.is_some() {
        super::state::ensure(cx);
        let view = cx.global_mut::<super::state::Ui>().usage();
        return real_usage(view, cx);
    }
    let t = cx.theme().clone();
    let home = crate::pages::home::usage::usage_state(cx);
    let last30 = stat_head(&home, false, cx);

    let shown = ui(cx).suggestions.clone();
    let mut tips = open_section("Suggestions", None, cx);
    let visible: Vec<usize> = (0..SUGGESTIONS.len()).filter(|i| shown.get(*i).copied().unwrap_or(true)).collect();
    for (k, &i) in visible.iter().enumerate() {
        let (ic, title, sub, action) = SUGGESTIONS[i];
        tips = tips.child(
            row(ElementId::Name(format!("tip-{i}").into()), title).flush()
                .lead(icon(glyph(ic, "spark"), 14., t.text1), 15., 43.)
                .role(Role::BODY)
                .sub(sub)
                .height(56.)
                .right(Button::secondary(ElementId::Name(format!("tip-act-{i}").into()), action).on_click(move |_, w, cx| update(w, cx, |s| s.suggestions[i] = false)))
                .last(k + 1 == visible.len()),
        );
    }
    // The sample's runs replace its old Top Pilots: By Pilot says the same, with the runs.
    let mut rest = vec![breakdown_section(&sample_breakdown(nova_data::now_ms()), &home, cx).into_any_element()];
    rest.extend(runs_parts(cx));
    if !visible.is_empty() {
        rest.push(tips.into_any_element());
    }
    stacked(Some(last30.into_any_element()), rest, cx)
}

/// One place your data goes, as an open row, not a boxed card: its icon, where, and what goes there on one line. The test handle keeps the old card's name.
fn data_row(glyph_: &'static str, title: &str, what: &[String], cx: &App) -> Div {
    let t = cx.theme();
    let sel = format!("info-card:{title}");
    let line = what.join(", ");
    let r = row(ElementId::Name(sel.clone().into()), title.to_string()).flush().lead(icon(glyph_, 16., t.text1), 15., 42.).role(Role::BODY).sub(line);
    div().debug_selector(move || sel).child(r)
}

/// Asks where to save the export, then has the core write it there (`export_all`).
pub(super) fn export_all(api: std::sync::Arc<nova_data::Api>, cx: &mut App) {
    let dir = cx.try_global::<nova_data::Data>().map(|d| d.paths.home.clone()).unwrap_or_default();
    let picked = cx.prompt_for_new_path(&dir, Some("sequence-export.zip"));
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(path))) = picked.await else { return };
        let done = super::real::settings(&api, "export_all", serde_json::json!({ "path": path.to_string_lossy() }));
        cx.update(|cx| match done {
            Ok(_) => nova_kit::overlays::toast(nova_kit::overlays::Toast::done("Exported"), cx),
            Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not export").detail(e), cx),
        });
    })
    .detach();
}

/// The Allow toggle's focus for the entry a denial card opened (made once per entry, focused on first draw).
struct AllowFocus(String, gpui::FocusHandle);
impl gpui::Global for AllowFocus {}

/// What an Allow row's rule lets through, as the hub answers it (1158 review): a command exactly, or with any arguments
/// when its rule is the command's first words; an edit tool, every edit of it inside a chat's folder.
fn grants(rule: &str) -> String {
    const FILE_TOOLS: &[&str] = &["Edit", "Write", "MultiEdit", "NotebookEdit", "fileChange", "applyPatch", "edit", "Read", "NotebookRead", "LS", "Glob", "Grep"];
    match rule.split_once(':') {
        // An exact rule for a file tool names the tool: a Write is not a Read.
        Some((tool, paths)) if FILE_TOOLS.contains(&tool) => format!("Exactly this {tool}: {paths}"),
        Some((_, cmd)) if nova_data::sequence_core::rulescope::covers_any_arguments(rule) => format!("This command with any arguments: {cmd}"),
        Some((_, cmd)) => format!("This exact command: {cmd}"),
        None => format!("Every {rule} inside a chat's folder"),
    }
}

/// The entry an `allow:<entry>` page argument names (a denial card's "Allow in Settings").
pub fn allow_entry(arg: &str) -> Option<&str> {
    arg.strip_prefix("allow:").filter(|e| !e.is_empty())
}
/// The Allow row's whole command: inset like the row's own text, and the row's bottom space under it (1158 review).
const COMMAND_INSET_X: f32 = 16.0;
const COMMAND_INSET_B: f32 = 12.0;
const COMMAND_WELL_X: f32 = 10.0;
const COMMAND_WELL_Y: f32 = 6.0;

/// The denied entry's row at the top of Privacy or Sandboxes: called out by its own Needs-you section, its Allow toggle focused, so one click (or
/// Space or Enter, the kit's activation keys) finishes what the denial card started; on saves the hub's rule for exactly that call (1158, `rule_of`), titled
/// with what it grants. A tool other than a command or an edit, or a wildcard or root entry (a denial's `what` can be
/// forged), draws no row and saves nothing.
pub fn allow_card(arg: &str, window: &mut Window, cx: &mut App) -> Option<Div> {
    let entry = allow_entry(arg)?.to_string();
    let rule = nova_data::sequence_core::denied::rule_of(&entry)?;
    let t = cx.theme().clone();
    if cx.try_global::<AllowFocus>().is_none_or(|f| f.0 != entry) {
        let handle = cx.focus_handle();
        window.focus(&handle, cx);
        cx.set_global(AllowFocus(entry.clone(), handle));
        super::scroll(cx).set_offset(point(gpui::px(0.), gpui::px(0.)));
    }
    let focus = cx.global::<AllowFocus>().1.clone();
    // The toggle draws the hub's rule (saved here, by an approval card, or loaded at launch); off is saved like on.
    let on = nova_data::api(cx).is_some_and(|api| api.hub.always_rules().contains(&rule));
    let says = grants(&rule);
    let toggle = div().debug_selector(|| "allow-toggle".into()).child(Toggle::new("allow-entry", on).focus(focus).on_change(move |on, w, cx| {
        if let Some(api) = nova_data::api(cx) {
            if on {
                api.hub.add_always(rule.clone());
            } else {
                let _ = api.remove_rule(rule.clone());
            }
        }
        w.refresh();
    }));
    let sel = format!("allow-row:{entry}");
    let said = format!("allow-grants:{says}");
    // 1158 review (PR 1273): a command is drawn whole, wrapped under the row, never cut to the row's one line: a forged
    // long denial cannot hide its tail. The row's title is the action the toggle takes; the command sits in a quiet
    // input well under it (ui pass: the blue fill and the loud text1 mono shouted over the settings page).
    let (title, command) = match says.split_once(": ") {
        Some((head, cmd)) => (head.to_string(), Some(cmd.to_string())),
        None => (says.clone(), None),
    };
    let mut title = format!("Allow {title}");
    title.replace_range(6..7, &title[6..7].to_ascii_lowercase());
    let whole = command.map(|cmd| {
        let sel = format!("allow-command:{cmd}");
        div().mx(u(COMMAND_INSET_X)).mb(u(COMMAND_INSET_B)).px(u(COMMAND_WELL_X)).py(u(COMMAND_WELL_Y)).rounded(u(nova_kit::units::radius::CARD)).bg(t.input_bg).border(nova_kit::units::hair(0.5)).border_color(t.border_card).child(
            label(cmd, Role::MONO_META, t.text2).w_full().min_w_0().whitespace_normal().debug_selector(move || sel.clone()),
        )
    });
    let card = open_section("Needs you", None, cx).child(
        div()
            .debug_selector(move || sel.clone())
            .child(div().debug_selector(move || said.clone()).child(row("allow-row", title).flush().sub("Denied in a run.").right(toggle).last(true)))
            .children(whole),
    );
    Some(gap(24., card))
}

thread_local! {
    /// Scenes: the rules the sample's Always allowed list shows.
    static SAMPLE_RULES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Scenes: the sample's Always allowed list shows these rules.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_rules(rules: &[&str]) {
    SAMPLE_RULES.with(|s| *s.borrow_mut() = rules.iter().map(|r| r.to_string()).collect());
}

/// What a `connector:<id>[:<scope>]` rule reads as: the connector's name while the store still has it (`(<scope>)`
/// when the rule is scoped), else the rule itself. Every other rule is [`grants`]' wording.
fn rule_title(rule: &str, names: &std::collections::BTreeMap<String, String>) -> String {
    let Some(rest) = rule.strip_prefix("connector:") else {
        return grants(rule);
    };
    let (id, scope) = rest.split_once(':').map_or((rest, None), |(id, s)| (id, Some(s)));
    match names.get(id) {
        Some(name) => scope.map_or_else(|| name.clone(), |s| format!("{name} ({s})")),
        None => rule.to_string(),
    }
}

/// The rules an approval's "Always allow" saved, as an open list under a quiet head (the workspaces' [`table`]
/// look): each row says what its rule lets through in the Allow row's [`grants`] words, a command's whole text wraps
/// in the same quiet well `allow_card` draws under its row, and an X takes the rule back (`api.remove_rule`, which
/// drops it from the hub and the store). A flush row draws its own hairline under it, so a rule with a well gets its
/// title line and well first and the hairline under both, matching the rows around it.
fn always_rules_list(api: Option<std::sync::Arc<nova_data::Api>>, cx: &mut App) -> Option<Div> {
    let t = cx.theme().clone();
    let rules = match &api {
        Some(a) => a.list_rules(),
        None => SAMPLE_RULES.with(|s| s.borrow().clone()),
    };
    let names: std::collections::BTreeMap<String, String> = api
        .as_ref()
        .and_then(|a| a.store.lock().ok().and_then(|s| s.connectors().ok()))
        .unwrap_or_default()
        .into_iter()
        .map(|c| (c.id, c.name))
        .collect();
    let pilots: std::collections::BTreeMap<String, String> = api
        .as_ref()
        .and_then(|a| a.store.lock().ok().and_then(|s| s.teammates().ok()))
        .unwrap_or_default()
        .into_iter()
        .map(|t| (t.id, t.name))
        .collect();
    let mut list = super::ui::table("Always allowed", cx);
    // Minimal friction: nothing saved, no list; it appears with the first rule.
    if rules.is_empty() {
        return None;
    }
    let n = rules.len();
    for (i, rule) in rules.iter().enumerate() {
        // Whom it covers: the Pilot it was kept for (its name while the store has it), or every Pilot.
        let (pilot, key) = nova_data::sequence_core::approval::rule_parts(rule);
        let whom = pilot.map_or_else(|| EVERY_PILOT.to_string(), |p| pilots.get(p).cloned().unwrap_or_else(|| p.to_string()));
        let for_sel = format!("rule-for-{i}:{whom}");
        let whom = div().debug_selector(move || for_sel.clone()).child(label(whom, Role::META, t.text2));
        let said = rule_title(key, &names);
        let sel = format!("rule-grants:{said}");
        let remove_sel = format!("rule-remove-{i}");
        let (a, r) = (api.clone(), rule.clone());
        let remove = Button::icon_only(ElementId::Name(format!("rule-x-{i}").into()), "x").on_click(move |_, w, _cx| {
            match &a {
                Some(a) => {
                    let _ = a.remove_rule(r.clone());
                }
                None => SAMPLE_RULES.with(|s| s.borrow_mut().retain(|x| *x != r)),
            }
            w.refresh();
        });
        let remove = div().debug_selector(move || remove_sel.clone()).child(remove);
        let (title, command) = match said.split_once(": ") {
            Some((head, cmd)) if !key.starts_with("connector:") => (head.to_string(), Some(cmd.to_string())),
            _ => (said, None),
        };
        let item = match command {
            None => div().debug_selector(move || sel.clone()).child(
                row(ElementId::Name(format!("rule-{i}").into()), title)
                    .flush()
                    .role(Role::BODY)
                    .right(div().flex().items_center().gap(u(nova_kit::units::sp_6)).child(whom).child(remove))
                    .last(i + 1 == n),
            ),
            Some(cmd) => {
                let wsel = format!("rule-command:{cmd}");
                let well = div()
                    .mb(u(COMMAND_INSET_B))
                    .px(u(COMMAND_WELL_X))
                    .py(u(COMMAND_WELL_Y))
                    .rounded(u(nova_kit::units::radius::CARD))
                    .bg(t.input_bg)
                    .border(nova_kit::units::hair(0.5))
                    .border_color(t.border_card)
                    .child(label(cmd, Role::MONO_META, t.text2).w_full().min_w_0().whitespace_normal().debug_selector(move || wsel.clone()));
                let line = div()
                    .id(ElementId::Name(format!("rule-{i}").into()))
                    .h(u(super::ui::ADD_ROW_H))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_shrink(1.)
                            .min_w_0()
                            .overflow_hidden()
                            .child(nova_kit::typeface::clip_line(label(title, Role::BODY, t.text1), 0.).w_auto().flex_shrink(1.).min_w_0()),
                    )
                    .child(div().flex_1())
                    .child(div().ml(u(nova_kit::units::sp_6)).flex_none().child(whom))
                    .child(div().ml(u(nova_kit::units::sp_6)).flex_none().child(remove));
                // Inset like the page's other rows ([`super::ui::ROW_PAD`] each side), its rule under it too.
                div()
                    .debug_selector(move || sel.clone())
                    .px(u(super::ui::ROW_PAD))
                    .child(line)
                    .child(well)
                    .when(i + 1 < n, |d| d.child(div().w_full().h(u(super::ui::TABLE_RULE_H)).bg(t.hairline)))
            }
        };
        list = list.child(item);
    }
    Some(list)
}

/// How sync works, said in a plain paragraph under the cards (1037, PR 1106 review; it wraps, a row's one line cut it). What the code does: the memory op log (notes,
/// never chats) goes between the person's own paired computers whenever the peer node runs (`seq_shell::peers::sync`),
/// QUIC encrypted between the two machines and every frame sealed again; n0's public relay carries it only when a
/// direct path fails, and sees no contents (`seq_peer::iroh`). There is no switch: pairing is the consent.
/// Privacy's one line while the saved settings cannot be read (1137).
pub const UNREADABLE_NOTE: &str = "These are the defaults: your saved privacy settings could not be read.";
/// Minimal friction: each of Where your data goes' lines is
/// one short phrase.
pub const SYNC_NOTE: &str = "Notes only, end-to-end encrypted";
/// What stays on this computer, as Where your data goes says it.
pub const ON_DEVICE: &str = "Chats, notes and keys";
/// What a model provider gets, as Where your data goes says it.
pub const TO_PROVIDERS: &str = "Only the message you send";

/// Whom an "Always allow" rule kept for every Pilot covers, as Security's Always allowed list says it.
pub const EVERY_PILOT: &str = crate::chat::items::EVERY_PILOT;

/// Security's two tabs (Settings condensation, slice 2): who and what may touch your data, and the checks a Pilot's work
/// passes before it merges (the old Checks page; `checks` is its route). Each tab is its route, so both keep their links.
pub fn security_tabs(on_checks: bool) -> Div {
    let tabs = nova_kit::controls::Segmented::view("security-tabs", SECURITY_TABS, usize::from(on_checks)).on_change(|i, w, cx| {
        let to = if i == 1 { "checks" } else { "privacy" };
        super::navigate(nova_shell::Route::SettingsPage(to.into()), w, cx);
    });
    div().debug_selector(|| "security-tabs".into()).flex().child(tabs)
}

/// The tabs' words: the second keeps the checks' purpose in its name, not under an access label.
pub const SECURITY_TABS: [&str; 2] = ["Access", "Before a Pilot merges"];

pub fn privacy(arg: &str, window: &mut Window, cx: &mut App) -> Div {
    let s =|v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let on_mac = data_row("laptop", &format!("On {}", this_device_lower()), &s(&[ON_DEVICE]), cx);
    let providers = data_row("globe", "Model providers", &s(&[TO_PROVIDERS]), cx);
    // No switch: pairing a computer in Devices is the consent. Owner, shot 30: a row like the two above it.
    let t = cx.theme().clone();
    let sync = row("p-sync", "Sync between your computers").flush().lead(icon("link", 16., t.text1), 15., 42.).role(Role::BODY).sub(SYNC_NOTE);
    // Export: the core zips every chat, setting and note to the file the person picks (the sample's draws inert).
    let export = match ui(cx).real.as_ref().map(|r| r.api.clone()) {
        Some(api) => Button::secondary("export-all", "Export").on_click(move |_, _, cx| export_all(api.clone(), cx)),
        None => Button::secondary("export-all", "Export"),
    };
    let data_card = open_section("Data", None, cx)
        .child(line("p-delete", "Delete chats after", app_setting("delete_after", cx), false).flush())
        .child(line("p-export", "Export everything", export, true).flush());
    let keys = open_section("Keys", None, cx)
        .child(line("p-keys", "Provider keys", Button::secondary("manage-keys", "Manage").on_click(go("providers")), false).flush())
        .child(line("p-touch", format!("Require {} to view a key", biometric()), app_switch("touch_id", cx), true).flush());
    let sandbox = open_section("Sandbox permissions", None, cx)
        .child(line("p-files", "Files", app_setting("files", cx), false).flush())
        .child(line("p-internet", "Internet", app_setting("internet", cx), false).flush())
        .child(line("p-terminal", "Terminal commands", app_setting("terminal", cx), true).flush());
    let telemetry = open_section("Telemetry", None, cx)
        .child(line("p-crash", "Crash reports", app_switch("crash_reports", cx), false).flush())
        .child(line("p-stats", "Usage stats", app_switch("usage_stats", cx), true).flush());
    let rules = always_rules_list(ui(cx).real.as_ref().map(|r| r.api.clone()), cx);
    let pending = allow_card(arg, window, cx);
    // While the stored document cannot be read the rows show the defaults, not what is saved (1137): say so, quietly.
    let unreadable = ui(cx).real.as_ref().is_some_and(|r| r.api.ui_store().lock().ok().and_then(|s| s.privacy_unreadable().ok()).unwrap_or(false));
    let note = unreadable.then(|| super::ui::subtitle(meta(UNREADABLE_NOTE, cx).debug_selector(|| "p-unreadable".into())));
    column("Security", None, cx)
        .child(super::ui::lead(security_tabs(false)))
        .children(note)
        .children(pending)
        .child(gap(super::ui::CARD_GAP, open_section("Where your data goes", None, cx).child(on_mac).child(providers).child(sync)))
        .child(gap(super::ui::CARD_GAP, data_card))
        .child(gap(super::ui::CARD_GAP, keys))
        .child(gap(super::ui::CARD_GAP, sandbox))
        .children(rules.map(|r| gap(super::ui::CARD_GAP, r)))
        .child(gap(super::ui::CARD_GAP, telemetry))
}

/// `dir` under `home` written with "~", else whole (as Advanced's Data folder row writes it).
fn home_path(dir: &std::path::Path, home: &std::path::Path) -> String {
    match dir.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/")),
        Err(_) => dir.to_string_lossy().into_owned(),
    }
}

/// Advanced's cards: Runtime, Developer and Reset.
pub fn advanced_cards(cx: &mut App) -> [Div; 3] {
    let t = cx.theme().clone();
    // The app has no logs dir: on the person's data the row is its data folder (`paths.data`, where usage.db and the
    // settings files live), opened in the system's file manager; the sample keeps its spec'd look.
    let (title, path, open) = match ui(cx).real.as_ref() {
        Some(r) => ("Data folder", home_path(&r.data, &r.home), Some(r.data.clone())),
        None => ("Logs folder", "~/Sequence/logs".to_string(), None),
    };
    let mut logs = div().flex().items_center().gap(u(12.)).child(meta(path, cx));
    let folder = Button::icon_only("open-logs", "folder");
    logs = logs.child(match open {
        Some(dir) => folder.on_click(move |_, _, cx| cx.open_with_system(&dir)),
        None => folder,
    });
    let sample = ui(cx).real.is_none();
    let runtime = open_section("Runtime", None, cx)
        .child(line("a-parallel", "Max parallel runs", app_setting("parallel_runs", cx), false).flush())
        .child(line("a-timeout", "Run timeout", app_setting("run_timeout", cx), false).flush())
        .child(line("a-author", "Git author", label("From your Git config", Role::SECONDARY, t.text2), false).flush().sub("The name on commits Pilots make"))
        .when(sample, |d| d.child(line("a-telemetry", "Telemetry", app_switch("telemetry", cx), false).flush()))
        .child(line("a-logs", title, logs, true).flush());
    // The Developer card's header opens Providers and its tabs (the long Developer page that repeated them is gone).
    let developer = open_section("Developer", Some(Button::new("open-developer", ButtonKind::Icon).icon("chevron-right").on_click(go("providers")).into_any_element()), cx)
        .child(line("a-settings-json", "settings.json", {
            // The app's local settings file, opened in the system's editor (the running app only).
            let open = Button::setting("open-settings-json", "Open", ButtonKind::Secondary).icon("external-link");
            match crate::pages::foundations::settings::data_dir() {
                Some(dir) => open.on_click(move |_, _, cx| cx.open_with_system(&dir.join(crate::pages::foundations::settings::FILE))),
                None => open,
            }
        }, !sample).flush().flush())
        .when(sample, |d| d.child(line("a-raw", "Show raw tool calls", app_switch("raw_tool_calls", cx), false).flush()))
        .when(sample, |d| d.child(line("a-experimental", "Experimental features", app_switch("experimental", cx), true).flush()));
    let reset = open_section("Reset", None, cx)
        .child(line(
            "a-reset",
            "Reset all settings",
            Button::secondary("reset-all", "Reset").on_click(|_, w, cx| super::state::reset_everything(w, cx)),
            !sample,
        ).flush().flush())
        .when(sample, |d| d.child(line("a-signout", "Sign out everywhere", Button::new("sign-out-all", ButtonKind::Destructive).label("Sign out"), true).flush()));
    [runtime, developer, reset]
}

#[cfg(test)]
mod allow_tests {
    use gpui::{Modifiers, TestAppContext};
    use nova_shell::{Chrome, Route};

    /// autonomy-2 item 1: a denial card's "Allow in Settings" (privacy/allow:<entry>) opens Privacy with that entry's
    /// row on screen and highlighted, its Allow toggle focused; one click saves the entry's hub rule (1158: a write's
    /// rule is its tool, the one its approval card saves).
    #[gpui::test]
    fn routing_to_privacy_allow_renders_the_entry_row_highlighted_with_its_toggle_focused(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(nova_kit::theme::init);
        let booted = nova_data::testing::boot_temp("privacy-allow");
        cx.update(|cx| nova_data::install(booted, cx));
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("privacy/allow:Write(src/**)".into()), Chrome::Mac));
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        let row = cx.debug_bounds("allow-row:Write(src/**)").expect("the denied entry's row is drawn highlighted");
        assert!(cx.debug_bounds("allow-grants:Every Write inside a chat's folder").is_some(), "the row says what it grants, not the entry's folder");
        let view = cx.debug_bounds("settings-scroll").expect("the settings column");
        assert!(row.top() >= view.top() && row.bottom() <= view.bottom(), "the row is in view: {row:?} in {view:?}");
        let focused = cx.update(|w, cx| cx.global::<super::AllowFocus>().1.is_focused(w));
        assert!(focused, "the Allow toggle has the keyboard focus");
        let toggle = cx.debug_bounds("allow-toggle").expect("the Allow toggle");
        cx.simulate_click(toggle.center(), Modifiers::none());
        cx.run_until_parked();
        let rules = cx.update(|_, cx| nova_data::api(cx).unwrap().hub.always_rules());
        assert_eq!(rules, ["Write"], "one click allows it");
    }

    /// Minimal friction (people can interpret things): the three "Where your data goes" lines are one short phrase
    /// each.
    #[test]
    fn where_your_data_goes_is_one_short_phrase_each() {
        let short = |s: &str| s.split_whitespace().count() <= 5 && !s.trim_end_matches('.').contains(". ");
        assert!(!short("Only the message you send, only to the model you pick"), "control: a list of clauses is not short");
        for s in [super::ON_DEVICE, super::TO_PROVIDERS, super::SYNC_NOTE] {
            assert!(short(s), "one short phrase: {s:?}");
        }
    }

    /// Without the argument, Privacy draws no Allow row.
    #[gpui::test]
    fn plain_privacy_draws_no_allow_row(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("privacy".into()), Chrome::Mac));
        cx.run_until_parked();
        assert!(cx.debug_bounds("allow-toggle").is_none());
    }

    /// A window on a throwaway store at Privacy, its api handle beside it.
    fn privacy_window<'a>(cx: &'a mut TestAppContext, tag: &str) -> (std::sync::Arc<nova_data::seq_shell::Api>, &'a mut gpui::VisualTestContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp(tag);
        let api = booted.api.clone();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("privacy".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(2200.)));
        vcx.run_until_parked();
        (api, vcx)
    }

    /// The Always allowed list shows every saved rule in the Allow row's own words, a command whole in its quiet
    /// well; a row's X takes the rule back from the hub and the store and the list drops it.
    #[gpui::test]
    fn the_always_allowed_list_shows_each_rule_and_remove_takes_it_back(cx: &mut TestAppContext) {
        let (api, cx) = privacy_window(cx, "privacy-rules");
        api.hub.add_always("Bash:git fetch".into());
        api.hub.add_always("Write".into());
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
        // The hub answers sorted: "Bash:git fetch" first, then "Write".
        assert!(cx.debug_bounds("rule-grants:This command with any arguments: git fetch").is_some(), "the command rule says what it grants");
        assert!(cx.debug_bounds("rule-command:git fetch").is_some(), "its command sits whole in the well");
        assert!(cx.debug_bounds("rule-grants:Every Write inside a chat's folder").is_some(), "the edit rule says what it grants");
        let x = cx.debug_bounds("rule-remove-1").expect("the Write rule's Remove");
        cx.simulate_click(x.center(), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(api.hub.always_rules(), ["Bash:git fetch"], "the hub no longer holds it");
        assert_eq!(api.store.lock().unwrap().rules().unwrap(), ["Bash:git fetch"], "the store no longer holds it");
        // A redraw of the page shows the one rule that is left.
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("rule-grants:This command with any arguments: git fetch").is_some(), "the kept rule still shows");
        assert!(cx.debug_bounds("rule-grants:Every Write inside a chat's folder").is_none(), "the removed rule's row is gone");
    }

    /// Always allow scopes: each row says whom its rule covers, the Pilot it was kept for (by name) or Every Pilot, and
    /// its Remove makes the next such call ask again.
    #[gpui::test]
    fn each_always_allowed_row_says_whom_it_covers_and_remove_asks_again(cx: &mut TestAppContext) {
        use nova_data::sequence_core::approval::{pilot_rule, Decision, Mode};
        let (api, cx) = privacy_window(cx, "privacy-rules-scope");
        let ada: nova_data::sequence_core::teammates::Teammate =
            nova_data::serde_json::from_value(nova_data::serde_json::json!({"id": "ada", "name": "Ada", "agent": "claude"})).unwrap();
        api.store.lock().unwrap().put_teammate(&ada).unwrap();
        let kept = pilot_rule("ada", "Bash:rm -rf build");
        api.hub.add_always(kept.clone());
        api.hub.add_always("Bash:git fetch".into());
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
        // Sorted: Ada's rule ("@ada/..") first, then the one for every Pilot.
        assert!(cx.debug_bounds("rule-for-0:Ada").is_some(), "Ada's rule says Ada");
        assert!(cx.debug_bounds("rule-for-1:Every Pilot").is_some(), "the other says Every Pilot");
        assert!(cx.debug_bounds("rule-command:rm -rf build").is_some(), "and what it allows");
        // A command's row is inset like the page's other rows: its title, whom and well never touch the card's sides.
        let (item, cmd) = (cx.debug_bounds("rule-grants:This exact command: rm -rf build").expect("the row"), cx.debug_bounds("rule-command:rm -rf build").unwrap());
        assert!(cmd.left() - item.left() >= nova_kit::units::u(super::super::ui::ROW_PAD + super::COMMAND_WELL_X), "the well sits a row's inset in: {item:?} {cmd:?}");
        let hub = api.hub.clone();
        hub.set_run_mode("ada-run", Mode::Ask);
        hub.set_run_pilot_id("ada-run", "ada", "Ada");
        let run = || {
            let hub = hub.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            nova_data::seq_shell::rt::spawn(async move {
                let _ = tx.send(hub.request("ada-run", "Bash", nova_data::serde_json::json!({"command": "rm -rf build"})).await);
            });
            rx
        };
        assert_eq!(run().recv_timeout(std::time::Duration::from_secs(5)).unwrap(), Decision::Allow, "control: the rule answers Ada");
        let x = cx.debug_bounds("rule-remove-0").expect("Ada's rule's Remove");
        cx.simulate_click(x.center(), Modifiers::none());
        cx.run_until_parked();
        assert!(!api.list_rules().contains(&kept) && !api.store.lock().unwrap().rules().unwrap().contains(&kept), "gone from the hub and the store");
        let answered = run();
        let mut asked = false;
        for _ in 0..500 {
            if let Some(q) = api.approvals_pending().into_iter().next() {
                assert!(api.respond_approval(q.id().to_string(), Decision::Deny));
                asked = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(asked, "removed: the next such call asks again");
        assert_eq!(answered.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), Decision::Deny);
    }

    /// Review of #128: an exact rule for a file tool says which tool it allows (a Write is not a Read), its paths in
    /// the well; a command's rule keeps its own words.
    #[gpui::test]
    fn an_exact_file_rule_names_its_tool(cx: &mut TestAppContext) {
        let (api, cx) = privacy_window(cx, "privacy-rules-tool");
        for r in ["Write:/elsewhere/notes.md", "Glob://server/share/**", "Bash:rm -rf build"] {
            api.hub.add_always(r.into());
        }
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("rule-grants:Exactly this Write: /elsewhere/notes.md").is_some(), "the Write says Write");
        assert!(cx.debug_bounds("rule-grants:Exactly this Glob: //server/share/**").is_some(), "the Glob says Glob");
        assert!(cx.debug_bounds("rule-command:/elsewhere/notes.md").is_some(), "its path in the well");
        assert!(cx.debug_bounds("rule-grants:This exact command: rm -rf build").is_some(), "control: a command keeps its words");
    }

    /// Contract change (people can interpret things; minimal friction; drop empty-state filler): with
    /// nothing saved there is no Always allowed list and no line saying so; it appears with the first rule.
    #[gpui::test]
    fn nothing_always_allowed_draws_no_list(cx: &mut TestAppContext) {
        let (_api, cx) = privacy_window(cx, "privacy-rules-empty");
        assert!(cx.debug_bounds("p-sync").is_some(), "control: the page drew");
        assert!(cx.debug_bounds("rules-empty").is_none() && cx.debug_bounds("section-head-Always allowed").is_none(), "no empty list");
    }
}

#[cfg(test)]
mod usage_tests {
    use gpui::{Modifiers, TestAppContext};
    use nova_shell::{Chrome, Route};

    use super::super::real::{Breakdown, DIMS, RANGES};

    /// R10j (usage like T3 Code's: tokens, sorted by dates and times): the breakdown groups what was used
    /// by model, agent or project over a range, newest first, and sorts by any column.
    #[test]
    fn usage_breaks_down_by_model_agent_and_project_over_a_range() {
        let now = 1_800_000_000_000;
        let b = super::sample_breakdown(now);
        assert_eq!((b.rows.len(), b.rows[0].len()), (RANGES.len(), DIMS.len()));
        let names = |r: usize, d: usize| b.rows[r][d].iter().map(|x| x.name.to_string()).collect::<Vec<_>>();
        // 7 days holds the events up to 168 hours back; Opus (50 days back) only in 90 days.
        assert!(!names(0, 0).contains(&"Opus 4.5".to_string()) && names(2, 0).contains(&"Opus 4.5".to_string()), "the range filters");
        assert_eq!(names(1, 0)[0], "Sonnet 5.5", "newest first: {:?}", names(1, 0));
        let sonnet = b.rows[1][0].iter().find(|r| r.name.as_ref() == "Sonnet 5.5").unwrap();
        assert_eq!(sonnet.tokens, 412_000 + 190_000, "one model's events add up");
        assert_eq!(names(1, 1).len(), 3, "by agent: Claude Code, Codex, Grok Build");
        assert_eq!(names(1, 2).len(), 2, "by project: website, mobile-app");
        let by_tokens: Vec<u64> = b.sorted(2, 0, 1, true).iter().map(|r| r.tokens).collect();
        assert!(by_tokens.windows(2).all(|w| w[0] >= w[1]), "Tokens falling: {by_tokens:?}");
        let by_name: Vec<String> = b.sorted(2, 0, 0, false).iter().map(|r| r.name.to_lowercase()).collect();
        assert!(by_name.windows(2).all(|w| w[0] <= w[1]), "Name rising: {by_name:?}");
        assert!(Breakdown::of(&[], now).sorted(1, 0, 2, true).is_empty(), "control: nothing used, no rows");
    }

    #[test]
    fn usage_breakdown_ranges_start_at_exact_local_midnights() {
        let ts = |s: &str| s.parse::<nova_data::jiff::Timestamp>().unwrap().as_millisecond();
        let now = ts("2026-10-08T12:00:00Z");
        let ev = |name: &str, at: i64, tokens: u64| (name.to_string(), "Claude Code".to_string(), "site".to_string(), at, tokens);
        let events = vec![
            ev("before-7", ts("2026-10-01T23:59:59.999Z"), 1),
            ev("start-7", ts("2026-10-02T00:00:00Z"), 2),
            ev("before-30", ts("2026-09-08T23:59:59.999Z"), 4),
            ev("start-30", ts("2026-09-09T00:00:00Z"), 8),
            ev("before-90", ts("2026-07-10T23:59:59.999Z"), 16),
            ev("start-90", ts("2026-07-11T00:00:00Z"), 32),
        ];
        let b = Breakdown::of_in(&events, now, &nova_data::jiff::tz::TimeZone::UTC);
        let total = |range: usize, name: &str| b.rows[range][0].iter().filter(|r| r.name.as_ref() == name).map(|r| r.tokens).sum::<u64>();
        assert_eq!(total(0, "before-7"), 0);
        assert_eq!(total(0, "start-7"), 2);
        assert_eq!(total(1, "before-30"), 0);
        assert_eq!(total(1, "start-30"), 8);
        assert_eq!(total(2, "before-90"), 0);
        assert_eq!(total(2, "start-90"), 32);
    }

    #[gpui::test]
    fn the_usage_page_lists_the_breakdown_and_a_head_sorts_it(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("usage".into()), Chrome::Mac));
        cx.run_until_parked();
        assert!(cx.debug_bounds("usage-row-0").is_some() && cx.debug_bounds("usage-dim").is_some() && cx.debug_bounds("usage-range").is_some());
        // Contract change (cost is not relevant to the person or the users; was Name, Tokens, Cost, Last used): Last
        // used is the third head.
        assert!(cx.debug_bounds("usage-head-2-desc").is_some(), "Last used, newest first, to start");
        let head = cx.debug_bounds("usage-head-1").expect("the Tokens head");
        cx.simulate_click(head.center(), Modifiers::none());
        cx.run_until_parked();
        assert!(cx.debug_bounds("usage-head-1-desc").is_some(), "a press on Tokens sorts by it, most first");
        cx.update(|_, cx| cx.set_global(super::UseTable::default()));
    }

    /// The chart is as wide as the rows under it (it stopped at 560 and left a quarter of the row empty).
    /// Contract change (one consistent chart): the chart is Home >
    /// Usage's card, whose plot keeps its card's inset on the right; it spans the row less that inset.
    #[gpui::test]
    fn the_chart_fills_its_row(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("usage".into()), Chrome::Mac));
        cx.run_until_parked();
        let chart = cx.debug_bounds("usage-chart").expect("the chart");
        // Not bunched together: the chart sits in its own bordered card, as wide as the rows.
        let card = cx.debug_bounds("usage-chart-card").expect("the chart's card");
        let row = cx.debug_bounds("usage-row-0").expect("a breakdown row");
        let px = |v: gpui::Pixels| f32::from(v);
        assert!((px(card.size.width) - px(row.size.width)).abs() < 1.0, "the card {card:?} as wide as a row {row:?}");
        assert!(px(chart.size.width) >= px(row.size.width) - 32.0, "chart {chart:?} spans the row {row:?} less its inset");
    }

    /// Settings > Usage was bunched together and its stats read oddly; the spacing must hold however big the numbers
    /// get: at the narrowest
    /// window and the largest numbers, every stat card holds its figure whole, the cards sit under the head, and the
    /// chart's card stands a clear gap under them.
    #[gpui::test]
    fn the_stats_fit_their_cards_and_stand_off_the_chart_at_any_size(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(crate::pages::home::scene(crate::pages::home::Preset::UsageStress), Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_MIN_W), gpui::px(864.)));
        cx.run_until_parked();
        // The sheet reads the root's size as the root draws it: a second frame lays it out at the new width.
        for _ in 0..2 {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            });
        }
        let sheet = cx.debug_bounds("usage-stats").expect("the stat cards");
        assert!(f32::from(sheet.right()) <= nova_kit::units::WINDOW_MIN_W, "laid out at the narrowest window: {sheet:?}");
        // Contract change (cost is not relevant to the person or the users; was Spend $12,346 first): the cards are
        // the range's tokens, runs and models.
        let used = cx.update(|_, cx| {
            let s = crate::pages::home::state(cx);
            crate::pages::home::usage::tokens_panel(&s, cx).1
        });
        assert!(cx.debug_bounds(Box::leak(format!("usage-stat-tokens:{used}").into_boxed_str())).is_some(), "the stress case is on screen");
        // Contract change (settings/data.rs: "Runs" and "Success" here repeated them with other
        // numbers; the Runs card said 1,234 over the Runs section's 27 for the same 30 days): one Runs figure, the
        // section's, so the cards are the tokens alone (was Tokens 1.2B and Runs 1,234).
        let figures = [crate::pages::home::data::tokens(used)];
        assert_eq!(figures, ["1.2B"]);
        assert!(cx.debug_bounds("usage-stat-value-1").is_none(), "no Runs card beside the Runs section");
        let value_role = nova_kit::typeface::Role { size: 24.0, ..nova_kit::typeface::Role::NAME };
        let mut lowest = gpui::px(0.);
        for (i, f) in figures.iter().enumerate() {
            let card = cx.debug_bounds(Box::leak(format!("usage-stat-value-{i}").into_boxed_str())).expect("a figure");
            let need = cx.update(|w, _| nova_kit::typeface::text_width(f, value_role, w));
            assert!(need <= f32::from(card.size.width) + 0.5, "{f} ({need}) fits whole in {card:?}");
            lowest = lowest.max(card.bottom());
        }
        let (head, stats, chart) = (cx.debug_bounds("usage-head").unwrap(), cx.debug_bounds("usage-stats").unwrap(), cx.debug_bounds("usage-chart-card").unwrap());
        assert!(stats.top() >= head.bottom(), "the cards sit under the head: {head:?} {stats:?}");
        assert!(lowest <= stats.bottom() + gpui::px(0.5), "every figure inside the cards' row");
        let gap = f32::from(chart.top() - stats.bottom());
        assert!(gap >= super::CHART_GAP - 0.5, "the chart's card stands {gap} under the cards");
        // The legend ends above the axis's top value (a wrapped one too: `a_wrapped_legend_stays_clear_of_the_axis`);
        // the table's last column stays in its row.
        let (legend, top) = (cx.debug_bounds("usage-legend").unwrap(), cx.debug_bounds("usage-y-2").unwrap());
        assert!(legend.bottom() <= top.top(), "the legend {legend:?} clear of the axis's top value {top:?}");
        let (last, row) = (cx.debug_bounds("usage-head-2-desc").expect("Last used"), cx.debug_bounds("usage-row-0").unwrap());
        assert!(last.right() <= row.right() && f32::from(row.right()) <= nova_kit::units::WINDOW_MIN_W, "Last used {last:?} inside its row {row:?}, in the window");
        // The runs' stats wrap rather than run into each other: each holds its name whole, inside the window.
        for (k, name) in super::super::metrics::STAT_NAMES {
            let b = cx.debug_bounds(Box::leak(format!("metrics-stat-{k}").into_boxed_str())).unwrap_or_else(|| panic!("the {k} stat"));
            let need = cx.update(|w, _| nova_kit::typeface::text_width(name, nova_kit::typeface::Role::CAPTION, w));
            assert!(need <= f32::from(b.size.width) + 0.5 && f32::from(b.right()) <= nova_kit::units::WINDOW_MIN_W, "{name} ({need}) whole in {b:?}");
        }
    }

    /// Grok 4, on the chart but never in the breakdown, read "20786d ago"; a model with no last use says nothing.
    #[test]
    fn a_model_never_seen_has_no_last_used() {
        let now = 1_800_000_000_000i64;
        assert_eq!(super::last_word(0, now), "");
        assert_eq!(super::last_word(now - 5 * 3_600_000, now), nova_kit::platform::ago(300));
    }

    /// The Spend card said $54 and the chart $344 for the same "last 30
    /// days", under three range controls: one range control, and for each range the lead card is what the chart draws.
    /// Contract change (cost is not relevant to the person or the users; was the Spend card against the spend chart):
    /// the Tokens card against the tokens chart.
    #[gpui::test]
    fn the_tokens_card_and_the_chart_agree_for_every_range(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("usage".into()), Chrome::Mac));
        cx.run_until_parked();
        assert!(cx.debug_bounds("usage-table-range").is_none() && cx.debug_bounds("usage-total").is_none(), "one range and one total on the page");
        let mut seen = Vec::new();
        for i in 0..3usize {
            let seg = cx.debug_bounds(Box::leak(format!("usage-range-seg{i}").into_boxed_str())).expect("the page's range");
            cx.simulate_click(seg.center(), Modifiers::none());
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
            let used = cx.update(|_, cx| {
                let s = crate::pages::home::state(cx);
                crate::pages::home::usage::tokens_panel(&s, cx).1
            });
            assert!(used > 0, "range {i}: the sample used tokens");
            let card = format!("usage-stat-tokens:{used}");
            let drawn = format!("usage-sum:{:.2}", used as f64);
            assert!(cx.debug_bounds(Box::leak(card.into_boxed_str())).is_some(), "range {i}: the Tokens card says {used}");
            assert!(cx.debug_bounds(Box::leak(drawn.into_boxed_str())).is_some(), "range {i}: the chart draws {used} in all");
            seen.push(used);
        }
        assert!(seen[0] < seen[1] && seen[1] < seen[2], "each range its own total: {seen:?}");
    }

    /// Cost is not relevant to the person or the users.
    /// Settings > Usage says no cost: no Spend card, no Cost column, no cost of a run and no person's or Pilot's spend.
    #[gpui::test]
    fn settings_usage_shows_no_cost(cx: &mut TestAppContext) {
        let money = |w: &str| w.contains("Cost") || w.contains("Spend") || w.contains('$');
        assert!(!super::STATS.iter().any(|w| money(w)), "{:?}", super::STATS);
        assert!(!super::USE_COLS.iter().any(|c| money(c.1)), "{:?}", super::USE_COLS);
        assert!(!super::super::metrics::STAT_NAMES.iter().any(|c| money(c.1)), "{:?}", super::super::metrics::STAT_NAMES);
        assert!(!super::super::data::SUGGESTIONS.iter().any(|s| money(s.1) || money(s.2)), "no suggestion talks money");
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("usage".into()), Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1600.)));
        cx.run_until_parked();
        for (i, name) in super::STATS.iter().enumerate() {
            assert!(cx.debug_bounds(Box::leak(format!("usage-stat-{i}").into_boxed_str())).is_some(), "the {name} card");
        }
        // The full-width Models card at the narrowest was filler; the table lists the models.
        // Contract change (Usage showed two run counts for the same 30 days:
        // one Runs figure, the top cards keep Tokens): was two cards, Tokens and Runs.
        assert!(cx.debug_bounds("usage-stat-1").is_none() && cx.debug_bounds("usage-head-3").is_none(), "one card, three columns");
        assert!(cx.debug_bounds("metrics-summary").is_some() && cx.debug_bounds("metrics-stat-cost").is_none(), "the runs, with no cost of a run");
        for m in super::super::metrics::sample().members {
            assert!(cx.debug_bounds(Box::leak(format!("metrics-member-{}", m.id).into_boxed_str())).is_some(), "{} has a row", m.id);
            assert!(cx.debug_bounds(Box::leak(format!("metrics-member-{}-spend", m.id).into_boxed_str())).is_none(), "{} with no spend", m.id);
        }
    }

    /// One consistent chart: Settings >
    /// Usage draws Home > Usage's chart, its series with their legend and its range, not a grey area of its own.
    /// Contract change (cost is not relevant to the person or the users; was the spend chart, a series a model): the
    /// tokens chart, a series a program.
    #[gpui::test]
    fn the_settings_chart_is_the_usage_pages(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("usage".into()), Chrome::Mac));
        cx.run_until_parked();
        assert!(cx.debug_bounds("usage-card").is_some(), "Home's chart card");
        assert!(cx.debug_bounds("usage-chip-claude").is_some() && cx.debug_bounds("usage-legend-chip-1").is_some(), "a series a program, with its legend");
        assert!(cx.debug_bounds("usage-range-seg2").is_some(), "the 7, 30 and 90 day range");
    }

    /// The last 30 days were a bare line with no axis, plainly unfinished.
    /// The chart has a y axis (zero and a round top), dated days on its x axis ending today, and a hover on every day.
    #[gpui::test]
    fn the_chart_has_axes_and_a_hover_per_day(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("usage".into()), Chrome::Mac));
        cx.run_until_parked();
        let plot = cx.debug_bounds("usage-plot").expect("the plot");
        assert!(cx.debug_bounds("usage-y-0").is_some() && cx.debug_bounds("usage-y-2").is_some(), "the y axis");
        assert!(cx.debug_bounds("usage-x-29").is_some(), "today is named on the x axis");
        for i in [0usize, 15, 29] {
            let p = cx.debug_bounds(Box::leak(format!("usage-point-{i}").into_boxed_str())).unwrap_or_else(|| panic!("day {i}"));
            assert!(p.left() >= plot.left() - gpui::px(0.5) && p.right() <= plot.right() + gpui::px(0.5), "day {i} {p:?} in {plot:?}");
        }
    }
}
