//! 402 Usage: Tokens (Settings > Usage's head, stat cards, chart card and table) and Limits. No cost anywhere (walk r6,
//! Max: "stuff like cost I don't care about... it's just not relevant for me nor for the users").

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::Segmented;
use nova_kit::overlays::Tooltip;
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_2, sp_8};

use crate::pages::foundations::usage_corner;
use nova_data::jiff;

use super::data::{tokens, Range};
use super::ui::{column, meta_ink};
use super::{backend, chart, real, update, HomeState, COLUMN, TOP};

// Heights and paddings by role (#1029), one name per place a design fixes a size.
/// The plot's height when nothing was used: a flat line needs little room, and 402's 143 px of air above it read as a
/// dead band. The plot rises by `TALL - ZERO_TALL`.
const ZERO_TALL: f32 = 32.;

/// The chart's geometry: the legend and the plot keep 24 in from the card's sides; the plot is 134 tall, the x axis's
/// words under it.
pub(super) const INSET: f32 = super::ui::PAD;
const TALL: f32 = 134.0;

/// What hovering a legend chip says: the program's tokens over the range on screen, never its cost (walk r6, Max:
/// "stuff like cost I don't care about... it's just not relevant for me nor for the users").
pub fn token_tip(name: &str, n: u64) -> String {
    format!("{name}: {} tokens", tokens(n))
}

/// Usage's views, in the switch's order (walk r6: no Cost).
pub const VIEWS: [&str; 2] = ["Tokens", "Limits"];

/// The word for every model Usage cannot name (a harness's own pass), listed last.
pub const OTHER: &str = "Other";

/// A provider's series colour (BRAND.md 18): Claude tangerine, OpenAI grass, Google deep sky, Cursor ink, xAI gold,
/// every other the third text. Never the sky: it is the signal.
pub fn provider_ink(p: Option<nova_kit::catalog::Provider>, t: &nova_kit::Theme) -> gpui::Hsla {
    use nova_kit::catalog::Provider;
    let dark = t.mode == nova_kit::theme::Mode::Dark;
    let hex = match p {
        Some(Provider::Anthropic) => if dark { 0xff9a4d } else { 0xff7a1a },
        Some(Provider::OpenAI) => if dark { 0x3fc27a } else { 0x1fb85c },
        Some(Provider::Google) => if dark { 0x4393de } else { 0x0b63bd },
        // Walk r6 (orchestrator on 402q: Composer 2 and Grok 4 both read as grey): xAI takes gold, so no two named
        // series share a grey.
        Some(Provider::Xai) => if dark { 0xe8c547 } else { 0xb08d00 },
        // Antigravity is Google's second program: a step of its deep sky, as the popover's meter draws it.
        Some(Provider::Antigravity) => return series(Some(Provider::Google), 1, t),
        // In dark the ink is near-white: a whole bar of it was "too much white on the black" (Max, Nov 23), so Cursor
        // takes the softer second text there.
        Some(Provider::Cursor) => return if dark { t.text2 } else { t.text1 },
        _ => return rest(t),
    };
    gpui::rgb(hex).into()
}

/// Every model past the named ones, and every other provider: the third text, a step darker in dark so it stays
/// apart from Cursor's softened ink.
pub fn rest(t: &nova_kit::Theme) -> gpui::Hsla {
    if t.mode == nova_kit::theme::Mode::Dark {
        nova_kit::controls::mix(t.text3, t.bg, 0.3)
    } else {
        t.text3
    }
}

/// The `step`th model of one provider on the chart: its colour, a lightness step further toward the ground each time.
/// The ink steps half as far, so its greys stay clear of the third text the rest takes.
pub fn series(p: Option<nova_kit::catalog::Provider>, step: usize, t: &nova_kit::Theme) -> gpui::Hsla {
    let k = if p == Some(nova_kit::catalog::Provider::Cursor) { 0.1 } else { 0.15 };
    nova_kit::controls::mix(provider_ink(p, t), t.bg, k * step as f32)
}

/// How far a chart with nothing spent rises: the whole plot above [`ZERO_TALL`] goes, so a $0 card is not a tall empty box.
pub(super) fn chart_lift(values: &[f64]) -> f32 {
    if values.iter().all(|v| *v <= 0.0) {
        TALL - ZERO_TALL
    } else {
        0.0
    }
}

/// One legend chip: the selector's tail, the word, the dot's colour and the hover's words.
struct Chip {
    key: String,
    word: SharedString,
    colour: gpui::Hsla,
    tip: String,
}

/// The day the sample's chart ends on, so its shots and tests read the same every day.
const SAMPLE_TODAY: jiff::civil::Date = jiff::civil::date(2026, 11, 29);

/// The day the chart ends on: today on the person's data.
fn today(s: &HomeState) -> jiff::civil::Date {
    if s.real {
        jiff::Zoned::now().date()
    } else {
        SAMPLE_TODAY
    }
}

/// The one chart card Usage and Settings > Usage share (walk r6, Max on 402, its type too loud: Settings' card system
/// is "a billion times better"): its legend (each chip hides or shows its series) and the chart, under the page's head
/// that says the period, the range and the total once. `id` names its parts. It flows: its legend, however many lines
/// it wraps to at a narrow width, then the plot under it (walk r6: at the narrowest Settings a wrapped chip sat on the
/// axis's top value).
fn chart_card(id: &'static str, s: &HomeState, layers: Vec<chart::Layer>, chips: Vec<Chip>, fmt: fn(f64) -> String, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let days = s.range.days() as usize;
    let values: Vec<f64> = (0..days).map(|d| layers.iter().map(|l| l.days.get(d).copied().unwrap_or(0.0)).sum()).collect();
    let lift = chart_lift(&values);
    let off = chart::hidden(id, cx);
    let plot = chart::plot(chart::Chart { id, range: s.range, today: today(s), layers, fmt, height: TALL - lift + 22. }, cx);
    let legend = legend_row(id, chips, &off, &t).map(|l| l.px(u(INSET)));
    div()
        .relative()
        .debug_selector(|| "usage-card".into())
        .flex()
        .flex_col()
        .gap(u(12.))
        .pb(u(sp_2))
        .children(legend)
        .child(div().relative().pr(u(INSET)).child(plot))
}

/// The legend maps colour to name and wraps, so nothing hides off the right edge. A press hides the series; its dot
/// goes hollow. Its words are the page's one muted label (walk r6: no colour of the legend's own).
fn legend_row(id: &'static str, chips: Vec<Chip>, off: &[String], t: &nova_kit::Theme) -> Option<Div> {
    if chips.is_empty() {
        return None;
    }
    let mut legend = div().debug_selector(move || format!("{id}-legend")).flex().flex_wrap().items_center().gap_x(u(sp_8)).gap_y(u(4.));
    {
        for (i, chip) in chips.into_iter().enumerate() {
            let key = chip.key;
            let hidden = off.contains(&key);
            let press_id = format!("{id}-chip-{key}");
            let dot = div().debug_selector(move || format!("{id}-legend-dot-{i}")).size(u(10.)).rounded_full();
            let dot = if hidden { dot.border(u(1.5)).border_color(chip.colour) } else { dot.bg(chip.colour) };
            let press = key.clone();
            legend = legend.child(
                div()
                    .id(ElementId::Name(press_id.into()))
                    .debug_selector(move || format!("usage-legend-chip-{i}"))
                    .flex()
                    .items_center()
                    .gap(u(6.))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| chart::toggle(id, &press, cx))
                    .tooltip(Tooltip::text(chip.tip))
                    .child(dot)
                    .child(label(chip.word, Role::META, t.text3).debug_selector(move || format!("{id}-chip-{key}")))
                    .when(hidden, |d| d.child(div().debug_selector(move || format!("usage-legend-off-{i}")))),
            );
        }
    }
    Some(legend)
}

/// The state Settings > Usage draws: Home's, its usage read once from the same store (walk r6, Max on Usage: "looks
/// much cleaner now... if it actually stays that consistent that's good").
pub(crate) fn usage_state(cx: &mut App) -> HomeState {
    let s = super::state(cx);
    if s.real && !s.usage_loaded {
        super::real::reload_usage(cx);
        return super::state(cx);
    }
    s
}

/// Usage's chart, its total and range left to the page's head; with the total it draws, for the head's Tokens card.
pub(crate) fn tokens_panel(s: &HomeState, cx: &mut App) -> (Div, u64) {
    tokens_card(s, cx)
}

/// The agent programs the token chart stacks by, in the legend's order: the store's word, its name and its maker.
const MAKERS: [(&str, &str, nova_kit::catalog::Provider); 6] = {
    use nova_kit::catalog::Provider as P;
    [("claude", "Claude", P::Anthropic), ("codex", "Codex", P::OpenAI), ("antigravity", "Antigravity", P::Antigravity), ("cursor", "Cursor", P::Cursor), ("gemini", "Gemini", P::Google), ("grok", "Grok Build", P::Xai)]
};

fn maker_name(key: &str) -> SharedString {
    match MAKERS.iter().find(|m| m.0 == key) {
        Some(m) => m.1.into(),
        None if key == "other" => OTHER.into(),
        None => crate::pages::settings::providers::provider_name(key).into(),
    }
}

fn maker_ink(key: &str, t: &nova_kit::Theme) -> gpui::Hsla {
    provider_ink(MAKERS.iter().find(|m| m.0 == key).map(|m| m.2), t)
}

/// One bar of tokens: its word, and each program's count.
pub type TokenBar = (SharedString, Vec<(String, u64)>);

/// Tokens per bar of `range` ending `today`, from `(day "YYYY-MM-DD", program, tokens)` rows; each bar's programs in
/// [`MAKERS`] order, then any other.
pub fn token_bars(range: Range, today: jiff::civil::Date, rows: &[(String, String, u64)]) -> Vec<TokenBar> {
    let mut programs: Vec<&str> = MAKERS.iter().map(|m| m.0).collect();
    for r in rows {
        if !programs.contains(&r.1.as_str()) {
            programs.push(&r.1);
        }
    }
    let mut out: Vec<TokenBar> = real::series(range, today, &[]).points.into_iter().map(|p| (p.0, Vec::new())).collect();
    for program in programs {
        let daily: Vec<(String, f64)> = rows.iter().filter(|r| r.1 == program).map(|r| (r.0.clone(), r.2 as f64)).collect();
        for (bar, point) in out.iter_mut().zip(real::series(range, today, &daily).points) {
            if point.1 > 0.0 {
                bar.1.push((program.to_string(), point.1 as u64));
            }
        }
    }
    out
}

/// The sample's bars (no usage store): each model's tokens spread over the bars as its spend is.
fn sample_token_bars(series: &super::data::Series) -> Vec<TokenBar> {
    let spent = |m: &SharedString| series.parts.iter().flatten().filter(|p| p.0 == *m).map(|p| p.1).sum::<f64>();
    series
        .points
        .iter()
        .enumerate()
        .map(|(i, (word, _))| {
            let mut by: Vec<(String, u64)> = Vec::new();
            for (m, usd) in series.parts.get(i).into_iter().flatten() {
                let Some(u) = series.models.iter().find(|u| u.model == *m) else { continue };
                let n = (u.tokens as f64 * usd / spent(m).max(1e-9)) as u64;
                let maker = nova_kit::catalog::provider_of(m);
                let key = MAKERS.iter().find(|k| Some(k.2) == maker).map_or("other", |k| k.0);
                match by.iter_mut().find(|p| p.0 == key) {
                    Some(p) => p.1 += n,
                    None => by.push((key.to_string(), n)),
                }
            }
            nova_data::sequence_core::sort::by_key(&mut by, |p| MAKERS.iter().position(|m| m.0 == p.0).unwrap_or(MAKERS.len()));
            (word.clone(), by)
        })
        .collect()
}

type TokenKey = (nova_data::Stamp, jiff::civil::Date);

/// The person's tokens for the three ranges, read off the foreground and kept by `usage.db`'s stamp and the day.
#[derive(Default)]
struct TokenCache {
    read: Option<(TokenKey, [Vec<TokenBar>; 3])>,
    reading: Option<TokenKey>,
}
impl gpui::Global for TokenCache {}

/// The kept bars of `range`, starting a read when the store or the day moved since; the older bars show meanwhile.
fn real_token_bars(range: Range, cx: &mut App) -> Vec<TokenBar> {
    let Some(b) = backend::back(cx) else { return Vec::new() };
    let now = jiff::Timestamp::now();
    let tz = jiff::tz::TimeZone::system();
    let today = now.to_zoned(tz.clone()).date();
    let key = (nova_data::usage_stamp(&b.data), today);
    let cache = cx.default_global::<TokenCache>();
    let stale = cache.read.as_ref().map(|r| &r.0) != Some(&key) && cache.reading.as_ref() != Some(&key);
    if stale {
        cache.reading = Some(key.clone());
        let since = now.as_millisecond() - 366 * 86_400_000;
        let task = cx.background_executor().spawn(async move {
            let events = b.api.usage_events(since).unwrap_or_default();
            let rows: Vec<(String, String, u64)> = events
                .iter()
                .filter_map(|e| Some((jiff::Timestamp::from_millisecond(e.ts).ok()?.to_zoned(tz.clone()).date().to_string(), e.provider.clone(), e.tokens())))
                .collect();
            Range::ALL.map(|r| token_bars(r, today, &rows))
        });
        cx.spawn(async move |cx| {
            let bars = task.await;
            let _ = cx.update(|cx| {
                cx.default_global::<TokenCache>().read = Some((key, bars));
                cx.refresh_windows();
            });
        })
        .detach();
    }
    cx.global::<TokenCache>().read.as_ref().map(|r| r.1[range.index()].clone()).unwrap_or_default()
}

/// Tokens per bar over the range on screen, stacked by program. A program the person has an account for is in the
/// legend even with no tokens yet, so a quiet one (Antigravity) never looks missing.
fn tokens_card(s: &HomeState, cx: &mut App) -> (Div, u64) {
    let t = cx.theme().clone();
    let data = if s.real { real_token_bars(s.range, cx) } else { sample_token_bars(s.spend()) };
    let mut keys: Vec<String> = s.plans.iter().map(|e| e.logo.clone()).collect();
    keys.extend(data.iter().flat_map(|b| b.1.iter().map(|p| p.0.clone())));
    nova_data::sequence_core::sort::by_key(&mut keys, |k| (MAKERS.iter().position(|m| m.0 == k).unwrap_or(MAKERS.len()), k.clone()));
    keys.dedup();
    let sum = |k: &str| data.iter().flat_map(|b| &b.1).filter(|p| p.0 == k).map(|p| p.1).sum::<u64>();
    let chips = keys.iter().map(|k| Chip { key: k.clone(), word: maker_name(k), colour: maker_ink(k, &t), tip: token_tip(&maker_name(k), sum(k)) }).collect();
    let total: u64 = keys.iter().map(|k| sum(k)).sum();
    let layers = keys
        .iter()
        .map(|k| chart::Layer {
            key: k.clone(),
            name: maker_name(k),
            colour: maker_ink(k, &t),
            days: data.iter().map(|b| b.1.iter().find(|p| p.0 == *k).map_or(0.0, |p| p.1 as f64)).collect(),
        })
        .collect();
    (chart_card("usage", s, layers, chips, chart::tokens_axis, cx), total)
}

/// Usage's switch (Tokens | Limits) and the refresh beside it, over the view. No Billing: it was plans and money
/// (walk r6, Max: "stuff like cost I don't care about... it's just not relevant for me nor for the users").
fn views(s: &HomeState, window: &mut Window, cx: &App) -> AnyElement {
    let switch = Segmented::view("usage-view", VIEWS, s.usage_view.index()).on_change(|i, window, cx| {
        update(window, cx, |s| s.usage_view = super::UsageView::ALL[i]);
    });
    let refresh = usage_corner::refresh_button("usage-refresh", super::limits::refresh, window, cx);
    div()
        .debug_selector(|| "usage-views".into())
        .flex()
        .items_center()
        .justify_end()
        .gap(u(8.))
        .child(switch)
        .child(refresh)
        .into_any_element()
}

pub fn body(s: &HomeState, window: &mut Window, cx: &mut App) -> AnyElement {
    let plans = &s.plans;
    let spent = !(s.by_model.is_empty() && s.spend().points.is_empty());
    // Nothing used and no plan is an empty column (minimal text, no "No usage yet").
    if !spent && plans.is_empty() && !s.real {
        return column("home-usage", COLUMN, TOP, Vec::new()).into_any_element();
    }
    let mut parts = vec![views(s, window, cx)];
    match s.usage_view {
        super::UsageView::Limits => {
            let now = nova_data::jiff::Timestamp::now().as_millisecond();
            // On the person's data an account without a number is its own section with the reason; only a keychain
            // sign-in keeps its row, for its one button. The sample's quiet accounts keep the one no-data line.
            let keychain = |e: &&usage_corner::Entry| e.why == Some(nova_data::seq_usage::ProbeReason::NeedsKeychain);
            let quiet: Vec<usage_corner::Entry> = plans.iter().filter(|e| e.limit.is_none() && (!s.real || keychain(e))).cloned().collect();
            let accounts: Vec<_> = super::limits::accounts(s.real, &s.limits, now).into_iter().filter(|a| !quiet.iter().any(|e| e.id == a.account_id)).collect();
            parts.extend(super::limits::body(&accounts, &quiet, plans, now, cx));
            if s.real && !plans.is_empty() {
                let t = cx.theme().clone();
                parts.push(div().debug_selector(|| "usage-plans-note".into()).child(label("From each CLI's last report", Role::META, meta_ink(&t))).into_any_element());
            }
        }
        super::UsageView::Tokens => {
            // Walk r6 (Max on 402, its type too loud: Settings' card system is "a billion times better"): Usage draws
            // Settings' head, stat cards, chart card and table, one system on both surfaces.
            if spent || s.real {
                parts.push(crate::pages::settings::system::usage_head(s, cx).into_any_element());
            }
            if !s.by_model.is_empty() {
                let b = crate::pages::settings::system::usage_breakdown(s, cx);
                parts.push(crate::pages::settings::system::breakdown_section(&b, s, cx).into_any_element());
            }
        }
    }
    column("home-usage", COLUMN, TOP, parts).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::data::ModelUsage;

    /// Contract change (walk r6, Max on Usage: "stuff like cost I don't care about... it's just not relevant for me nor
    /// for the users"; was: spend not split by model is one line in the second text, with no legend). The chart counts
    /// tokens by program: one program's tokens are one line in its maker's colour, never the sky, named by its one
    /// chip; the month draws a point a day.
    #[gpui::test]
    fn one_program_is_one_line_in_its_makers_colour(cx: &mut gpui::TestAppContext) {
        use super::super::data::Series;
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::Usage), nova_shell::Chrome::Mac));
        cx.update(|_, cx| {
            let s = cx.global_mut::<HomeState>();
            let opus = ModelUsage { model: "Opus 5.5".into(), runs: 3, tokens: 900_000, spend_usd: 3.0, priced: true };
            s.plans = Vec::new();
            s.by_model = vec![opus.clone()];
            s.series = Range::ALL
                .iter()
                .map(|r| Series {
                    total_usd: 3.0,
                    points: (0..r.days()).map(|i| (gpui::SharedString::from(i.to_string()), 0.1)).collect(),
                    highlight: None,
                    parts: (0..r.days()).map(|_| vec![(gpui::SharedString::from("Opus 5.5"), 0.1)]).collect(),
                    models: vec![opus.clone()],
                })
                .collect();
        });
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("usage-plot").is_some(), "the line is drawn");
        assert_eq!(cx.debug_bounds("usage-point-29").map(|_| ()), Some(()), "thirty days, a point a day");
        assert!(cx.debug_bounds("usage-chip-claude").is_some() && cx.debug_bounds("usage-legend-chip-1").is_none(), "one program, one chip");
        for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
            let ink = provider_ink(Some(nova_kit::catalog::Provider::Anthropic), &t);
            assert!(ink != t.primary && ink != t.signal, "{:?}: the line's colour is its maker's, not the sky", t.mode);
        }
    }

    /// Usage colours by provider: every colour the chart and the popover's meter can show (each provider's steps, up
    /// to four, and the quiet rest) reads apart from every other and from the sky signal, in both themes; a program is
    /// its maker's ink, one Usage cannot place the quiet rest; in dark nothing is near-white.
    #[test]
    fn series_colours_read_apart_and_never_the_signal() {
        use nova_kit::catalog::Provider;
        let far = |a: gpui::Hsla, b: gpui::Hsla| {
            let (a, b) = (a.to_rgb(), b.to_rgb());
            ((a.r - b.r).powi(2) + (a.g - b.g).powi(2) + (a.b - b.b).powi(2)).sqrt()
        };
        let sky: gpui::Hsla = gpui::rgb(0x7cc4ff).into();
        for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
            let mut all: Vec<(String, gpui::Hsla)> = vec![("rest".into(), rest(&t))];
            for p in [Provider::Anthropic, Provider::OpenAI, Provider::Google, Provider::Cursor, Provider::Xai] {
                for k in 0..4 {
                    all.push((format!("{p:?} {k}"), series(Some(p), k, &t)));
                }
            }
            for (i, (n, c)) in all.iter().enumerate() {
                if t.mode == nova_kit::theme::Mode::Dark {
                    assert!(c.l <= t.text2.l + 0.01, "{n}: no near-white series on the black ({})", c.l);
                }
                for s in [sky, t.signal] {
                    assert!(far(*c, s) > 0.12, "{:?} {n}: never the signal ({})", t.mode, far(*c, s));
                }
                for (m, d) in &all[..i] {
                    assert!(far(*c, *d) > 0.06, "{:?} {n} and {m} read apart ({})", t.mode, far(*c, *d));
                }
            }
            // Contract change (walk r6, Max: "stuff like cost I don't care about... it's just not relevant for me nor
            // for the users"; was: each model of the spend chart and By model's dots took a step, past four the quiet
            // rest): the chart colours by program, a program its maker's ink.
            for (key, _, p) in MAKERS {
                assert_eq!(maker_ink(key, &t), provider_ink(Some(p), &t), "{key}");
            }
            assert_eq!(maker_ink("other", &t), rest(&t), "a program Usage cannot place is the quiet rest");
        }
    }

    /// The sample's every bar is split by model, and the parts add up to the bar.
    #[test]
    fn the_sample_bars_split_by_model() {
        use super::super::data::{sample_parts, HomeSource};
        let f = super::super::data::Fixtures;
        for r in Range::ALL {
            let s = f.series(r);
            assert_eq!(s.parts.len(), s.points.len(), "{r:?}: every bar split");
            for (p, parts) in s.points.iter().zip(&s.parts) {
                assert!((parts.iter().map(|x| x.1).sum::<f64>() - p.1).abs() < 1e-6, "{r:?}: the parts add up to the bar");
            }
        }
        assert!(sample_parts(&[], &[]).is_empty());
    }

    /// T82 (owner: "I'm clicking week ... the by model under doesn't change"): each range carries its own By model rows,
    /// and the table follows the range on screen.
    #[test]
    fn by_model_follows_the_selected_range() {
        let mut s = super::super::HomeState::from(&super::super::data::Fixtures);
        let rows = |s: &super::super::HomeState| s.spend().models.iter().map(|m| (m.model.to_string(), m.runs, (m.spend_usd * 100.).round() as i64)).collect::<Vec<_>>();
        s.range = Range::Week;
        let week = rows(&s);
        s.range = Range::Quarter;
        let year = rows(&s);
        assert_eq!(week.len(), 4, "{week:?}");
        assert_ne!(week, year, "a different range, different rows");
        let total = |s: &super::super::HomeState| s.spend().models.iter().map(|m| m.spend_usd).sum::<f64>();
        assert!((total(&s) - s.spend().points.iter().map(|p| p.1).sum::<f64>()).abs() < 1e-6, "the rows add up to the range's bars");
    }

    /// T81 (owner: "some models are hiding left to right; scroll that, colours, hover for stats"): with eight models
    /// the legend wraps inside the card, at most two rows, each chip a 10 px dot in its series colour. Contract change
    /// (walk r6, Max: "stuff like cost I don't care about... it's just not relevant for me nor for the users"; was: the
    /// hover said the model's tokens, cost and runs, a chip a model): a chip a program, and its hover says that
    /// program's tokens, never a cost.
    #[gpui::test]
    fn eight_models_wrap_onto_two_legend_rows_inside_the_card(cx: &mut gpui::TestAppContext) {
        use super::super::data::Fixtures;
        struct Probe(super::super::HomeState);
        impl gpui::Render for Probe {
            fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
                div().w(u(COLUMN)).child(tokens_card(&self.0, cx).0)
            }
        }
        let names = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-fable-5-1", "gpt-6.1-sol", "gpt-6-sol", "claude-haiku-5", "gemini-3-pro", "grok-5"];
        let models: Vec<ModelUsage> = names.iter().enumerate().map(|(i, n)| ModelUsage { model: (*n).into(), runs: 10 + i as u32, tokens: 1_000_000 * (i as u64 + 1), spend_usd: 1500.0 / (i as f64 + 1.0), priced: true }).collect();
        let mut s = super::super::HomeState::from(&Fixtures);
        s.range = Range::Quarter;
        s.by_model = models.clone();
        let at = s.range.index();
        s.series[at].models = models.clone();
        s.series[at].parts = super::super::data::sample_parts(&s.series[at].points, &models);
        assert_eq!(s.series[at].parts.len(), s.series[at].points.len(), "the bars are split, so the legend shows");
        cx.update(nova_kit::theme::init);
        let (_, cx) = cx.add_window_view(|_, _| Probe(s));
        cx.run_until_parked();
        let card = cx.debug_bounds("usage-card").expect("the card");
        let chips: Vec<_> = (0..).map_while(|i| cx.debug_bounds(Box::leak(format!("usage-legend-chip-{i}").into_boxed_str()))).collect();
        assert!((4..=MAKERS.len() + 1).contains(&chips.len()), "a chip a program: {}", chips.len());
        for p in ["claude", "codex", "gemini", "grok"] {
            assert!(cx.debug_bounds(Box::leak(format!("usage-chip-{p}").into_boxed_str())).is_some(), "{p} is in the legend");
        }
        let mut tops: Vec<i32> = chips.iter().map(|c| f32::from(c.top()).round() as i32).collect();
        tops.dedup();
        assert!(tops.len() <= 2, "the legend wraps onto at most two rows: {tops:?}");
        for (i, c) in chips.iter().enumerate() {
            assert!(c.left() >= card.left() && c.right() <= card.right() && c.bottom() <= card.bottom(), "chip {i} {c:?} inside the card {card:?}");
        }
        assert_eq!(token_tip("Claude", 1_200_000), "Claude: 1.2M tokens", "the hover says tokens, no cost");
        assert!(include_str!("usage.rs").contains("tip: token_tip("), "a chip shows its program's tokens on hover");
    }

    /// Walk r6 (coordinator on the narrowest Settings > Usage: a wrapped chip, "Grok 4", sat on the axis's top value):
    /// Settings' bare card flows, so a legend wrapped to two lines pushes the plot down and ends above the y axis's top
    /// value.
    #[gpui::test]
    fn a_wrapped_legend_stays_clear_of_the_axis(cx: &mut gpui::TestAppContext) {
        use super::super::data::{sample_parts, Fixtures};
        struct Probe(super::super::HomeState);
        impl gpui::Render for Probe {
            fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
                div().w(u(360.)).child(tokens_card(&self.0, cx).0)
            }
        }
        let names = ["claude-opus-5-5", "gpt-6-sol", "gemini-3-pro", "grok-5", "composer-2"];
        let models: Vec<ModelUsage> = names.iter().enumerate().map(|(i, n)| ModelUsage { model: (*n).into(), runs: 5, tokens: 1_000_000 * (i as u64 + 1), spend_usd: 10.0, priced: true }).collect();
        let mut s = super::super::HomeState::from(&Fixtures);
        let at = s.range.index();
        s.series[at].models = models.clone();
        s.series[at].parts = sample_parts(&s.series[at].points, &models);
        cx.update(nova_kit::theme::init);
        let (_, cx) = cx.add_window_view(|_, _| Probe(s));
        cx.run_until_parked();
        let (legend, top) = (cx.debug_bounds("usage-legend").expect("the legend"), cx.debug_bounds("usage-y-2").expect("the axis's top value"));
        assert!(f32::from(legend.size.height) > 24.0, "at 360 the chips wrap to two lines: {legend:?}");
        assert!(legend.bottom() <= top.top(), "the legend {legend:?} clear of the axis's top value {top:?}");
    }

    /// BRAND 6 (spacing pass, Nov 23): Home's cards keep the 24 step in from their edge (the padding was 20, off the
    /// scale), and the legend's entries sit 16 apart (they sat 18).
    #[gpui::test]
    fn home_cards_pad_on_the_brand_scale(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::Usage), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        cx.run_until_parked();
        // The legend spans the card and keeps its entries 24 in (it was placed 24 in while the card had a title line).
        let (card, chip) = (cx.debug_bounds("usage-card").expect("the chart card"), cx.debug_bounds("usage-legend-chip-0").expect("its first chip"));
        assert_eq!(f32::from(chip.left() - card.left()), 24.0, "the legend sits 24 in from the card");
    }

    /// Usage-truth slice 9 (T3 Code's Limits, Max's shot Nov 23): the Limits view draws a card per window, each inside
    /// the Home column with its bar, the used share hatched, the even-pace tick and the reset chip where the window
    /// has them (kind Other has no tick); an unknown account shows only why, an as-of one keeps its time for hover; an
    /// account with no plan data stays on the one quiet line; a bar's click opens that window's detail.
    #[gpui::test]
    fn limits_view_draws_a_card_per_window_and_opens_its_detail(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::Usage), nova_shell::Chrome::Mac));
        let at = |cx: &mut gpui::VisualTestContext, s: String| cx.debug_bounds(Box::leak(s.into_boxed_str()));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        cx.run_until_parked();
        // Contract change (walk r6, Max: "stuff like cost I don't care about... it's just not relevant for me nor for
        // the users"; was Cost | Tokens | Limits, Cost first): Tokens opens first and Limits is the switch's second.
        assert!(at(cx, "limits-section-acc_claude_work".into()).is_none(), "Tokens opens first");
        assert!(at(cx, "usage-view-seg2".into()).is_none() && super::VIEWS == ["Tokens", "Limits"], "no Cost view");
        let tab = at(cx, "usage-view-seg1".into()).expect("the switch's Limits");
        cx.simulate_click(tab.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        let col = at(cx, "home-page-column".into()).expect("the column");
        let now = nova_data::jiff::Timestamp::now().as_millisecond();
        for a in super::super::limits::sample(now) {
            if let nova_data::seq_shell::accounts::LimitState::Unknown { .. } = a.state {
                assert!(at(cx, format!("limits-unknown-{}", a.account_id)).is_some(), "{}: unknown says why", a.account_id);
                assert!(a.windows.is_empty());
                continue;
            }
            let as_of = matches!(a.state, nova_data::seq_shell::accounts::LimitState::AsOf { .. });
            for w in &a.windows {
                let key = format!("{}-{}", a.account_id, w.id);
                let card = at(cx, format!("limits-card-{key}")).unwrap_or_else(|| panic!("{key}: a card"));
                assert!(card.left() >= col.left() && card.right() <= col.right(), "{key}: inside the column");
                assert!(at(cx, format!("limits-bar-{key}")).is_some(), "{key}: its bar");
                // Contract change (coordinator on pop4: used everywhere, as the popover says it; was the share left filled
                // and the used share hatched): the card says the share used and its bar fills by it.
                let used = super::super::limits::used(w);
                assert!(at(cx, format!("limits-used-{key}:{used}%")).is_some(), "{key}: the share used");
                let (bar, fill) = (at(cx, format!("limits-bar-{key}")).unwrap(), at(cx, format!("limits-fill-{key}")).unwrap());
                let share = f32::from(fill.size.width) / f32::from(bar.size.width);
                assert!((share - used as f32 / 100.0).abs() <= 0.01, "{key}: the bar fills by the share used: {share}");
                assert!(at(cx, format!("limits-hatch-{key}")).is_none(), "{key}: no hatch");
                assert_eq!(at(cx, format!("limits-tick-{key}")).is_some(), super::super::limits::pace(w, now).is_some(), "{key}: the pace tick");
                assert_eq!(at(cx, format!("limits-reset-{key}")).is_some(), w.resets_at.is_some(), "{key}: the reset chip");
                assert_eq!(at(cx, format!("limits-asof-{key}")).is_some(), as_of, "{key}: as-of only when read a while ago");
            }
        }
        assert!(at(cx, "usage-none-acc_claude_key".into()).is_some(), "the key stays on the no-data line");
        assert!(at(cx, "limits-detail".into()).is_none());
        let bar = at(cx, "limits-bar-acc_claude_work-weekly".into()).unwrap();
        cx.simulate_click(bar.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(at(cx, "limits-detail".into()).is_some(), "a click opens the window's detail");
    }

    /// W5: on the person's data with nothing used and no plan reports (a free plan) the page still shows its chart at
    /// zero, never an empty page. Contract change (walk r6, Max: "People aren't stupid... minimal friction"; was: a
    /// "No tokens yet" note under the chart): the zeroed chart says it alone.
    #[gpui::test]
    fn a_free_plan_with_nothing_used_shows_its_zeroed_chart_alone(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::Usage), nova_shell::Chrome::Mac));
        cx.update(|_, cx| {
            let s = cx.global_mut::<HomeState>();
            s.real = true;
            s.plans = Vec::new();
            s.by_model = Vec::new();
            s.series = (0..3).map(|_| crate::pages::home::data::Series { total_usd: 0.0, points: Vec::new(), highlight: None, parts: Vec::new(), models: Vec::new() }).collect();
        });
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("usage-card").is_some(), "the chart is drawn at zero");
        assert!(cx.debug_bounds("usage-free").is_none(), "no note under it");
        assert!(cx.debug_bounds("usage-plans").is_none());
    }

    /// The free-plan Usage (402f) is its zeroed chart in the one column, and a chart with nothing used drops the plot's
    /// dead band. Contract change (walk r6, Max: "People aren't stupid... minimal friction"; was: a one empty line note
    /// one card gap under the chart): no note. The chart's card is Settings' (Max on 402: Settings' card system is "a
    /// billion times better").
    #[gpui::test]
    fn the_free_plan_usage_is_its_zeroed_chart_in_the_one_column(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::UsageFree), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        cx.run_until_parked();
        let card = cx.debug_bounds("usage-chart-card").expect("the chart's card");
        let col = cx.debug_bounds("home-page-column").expect("the column");
        let plot = cx.debug_bounds("usage-plot").expect("the zeroed plot");
        assert!(cx.debug_bounds("usage-free").is_none() && cx.debug_bounds("usage-free-note").is_none(), "no note under the chart");
        assert!(plot.size.height < gpui::px(TALL) && chart_lift(&[0.0]) > 0.0 && chart_lift(&[1.0]) == 0.0, "a zero chart drops the dead band: {plot:?}");
        assert_eq!((card.left(), card.right()), (col.left(), col.right()), "the card fills the one column");
    }

    /// Antigravity signed in only in the keychain (402k): its row says to sign in with Google and offers the one button
    /// that reads the keychain; no other row offers it.
    #[gpui::test]
    fn a_keychain_sign_in_row_offers_the_one_button(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::UsageKeychain), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("usage-none-default-antigravity").is_some(), "the row says why");
        assert!(cx.debug_bounds("usage-keychain-default-antigravity").is_some(), "the button is drawn");
        assert!(cx.debug_bounds("usage-keychain-acc_claude_work").is_none(), "only the keychain row has it");
        assert_eq!(
            crate::pages::foundations::usage_corner::none_text(Some(nova_data::seq_usage::ProbeReason::NeedsKeychain)),
            "Sign in with Google to see Antigravity limits"
        );
    }

    /// Walk r6, 21: "the chart within the last 90 days doesn't even show up" (ninety bars 10 apart in an 832 px plot had
    /// a negative width), and its axis printed all ninety day numbers into one smear. At 90 days the chart draws thirteen
    /// weekly points across the plot, each a hover column wider than zero, names at most seven, and has a y axis.
    #[gpui::test]
    fn ninety_days_draw_thirteen_weekly_points_on_a_readable_axis(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::UsageQuarter), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        cx.run_until_parked();
        let at = |cx: &mut gpui::VisualTestContext, s: String| cx.debug_bounds(Box::leak(s.into_boxed_str()));
        let plot = at(cx, "usage-plot".into()).expect("the plot");
        assert!(f32::from(plot.size.width) > 600. && f32::from(plot.size.height) > 80., "{plot:?}");
        for i in 0..13 {
            let p = at(cx, format!("usage-point-{i}")).unwrap_or_else(|| panic!("week {i}"));
            assert!(f32::from(p.size.width) > 1. && p.left() >= plot.left() - gpui::px(0.5) && p.right() <= plot.right() + gpui::px(0.5), "week {i}: {p:?} in {plot:?}");
        }
        assert!(at(cx, "usage-point-13".into()).is_none(), "a point a week, not a day");
        let named = (0..13).filter(|i| at(cx, format!("usage-x-{i}")).is_some()).count();
        assert!((1..=7).contains(&named), "{named} words on the x axis");
        assert!(at(cx, "usage-x-12".into()).is_some(), "this week is named");
        assert!(at(cx, "usage-y-0".into()).is_some() && at(cx, "usage-y-2".into()).is_some(), "the y axis's zero and top");
        // The hover readout: the week, its total and a row a series, at once.
        let last = at(cx, "usage-point-12".into()).unwrap();
        cx.simulate_mouse_move(last.center(), None, gpui::Modifiers::none());
        cx.executor().advance_clock(std::time::Duration::from_millis(1));
        cx.run_until_parked();
        assert!(at(cx, "usage-readout".into()).is_some(), "the readout shows on hover");
    }

    /// Walk r6 (owner: "make sure it opens up properly"): a new range rises from the axis on the kit's curve, and
    /// under reduced motion it lands at once.
    #[gpui::test]
    fn a_new_range_rises_and_lands_at_once_under_reduced_motion(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::Usage), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        cx.run_until_parked();
        let quarter = cx.debug_bounds("usage-range-seg2").expect("90 days");
        cx.simulate_click(quarter.center(), gpui::Modifiers::none());
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(cx.update(|_, cx| super::super::chart::rising("usage", cx)), "the new range rises");
        cx.update(|_, cx| cx.set_reduce_motion(true));
        let week = cx.debug_bounds("usage-range-seg0").expect("7 days");
        cx.simulate_click(week.center(), gpui::Modifiers::none());
        cx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(!cx.update(|_, cx| super::super::chart::rising("usage", cx)), "reduced motion: at once");
    }

    /// Walk r6, 12 and 21 ("you can see different models"): a legend chip hides its series and shows it again.
    #[gpui::test]
    fn a_legend_chip_hides_and_shows_its_series(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::Usage), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        cx.run_until_parked();
        let chip = cx.debug_bounds("usage-legend-chip-0").expect("the first chip");
        cx.simulate_click(chip.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        let off = cx.update(|_, cx| super::super::chart::hidden("usage", cx));
        assert_eq!(off.len(), 1, "one series hidden: {off:?}");
        assert!(cx.debug_bounds("usage-legend-off-0").is_some(), "the chip says it is off");
        cx.simulate_click(chip.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(cx.update(|_, cx| super::super::chart::hidden("usage", cx)).is_empty(), "shown again");
    }

    /// Contract change (walk r4 lane S: "should be 7 days, 30 days, 90 days"; T80 read "Last 7 days", Month, Year): the
    /// range switch's words.
    #[test]
    fn the_ranges_read_7_30_and_90_days() {
        assert_eq!(Range::ALL.map(Range::word), ["7 days", "30 days", "90 days"]);
    }

    /// Contract change (walk r6, 12 and 21: the bars were "so un-well made"; was 402's rounded bars, owner 02:03Z "the
    /// Month shows only 14 days"). The Month still draws every one of its days: thirty points spread over the plot, the
    /// first at its left edge and today at its right, and the week's seven.
    #[gpui::test]
    fn the_month_is_thirty_points_edge_to_edge(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::Usage), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        cx.run_until_parked();
        let at = |cx: &mut gpui::VisualTestContext, s: String| cx.debug_bounds(Box::leak(s.into_boxed_str()));
        let plot = at(cx, "usage-plot".into()).expect("the plot");
        let (first, last) = (at(cx, "usage-point-0".into()).expect("day 1"), at(cx, "usage-point-29".into()).expect("today"));
        assert!(at(cx, "usage-point-30".into()).is_none());
        assert!((first.left() - plot.left()).abs() < gpui::px(0.5) && (last.right() - plot.right()).abs() < gpui::px(0.5), "{first:?} {last:?} {plot:?}");
        let card = at(cx, "usage-card".into()).unwrap();
        assert!(plot.right() <= card.right() - gpui::px(INSET - 0.5), "the plot keeps the card's 24 inset on the right");
    }

    /// Max (Nov 27 2026 walk): "Tokens should be like the same as cost, and you see monthly year ... I don't know why
    /// it doesn't show Antigravity". Tokens draws the chart with the range switch, one chip per provider, above the
    /// table. Contract change (walk r6, Max: "stuff like cost I don't care about... it's just not relevant for me nor
    /// for the users"; was a Cost view first): Usage opens on Tokens. Contract change (walk r6, Max on 402, its type
    /// too loud: Settings' card system is "a billion times better"; was "76.9M tokens" over the chart): the total is
    /// the head's Tokens card, the chart sits in Settings' card and the table is Settings'.
    #[gpui::test]
    fn tokens_draws_the_chart_with_ranges_and_every_provider(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::UsageKeychain), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1000.)));
        cx.run_until_parked();
        let at = |cx: &mut gpui::VisualTestContext, s: &str| cx.debug_bounds(Box::leak(s.to_string().into_boxed_str()));
        let tab = at(cx, "usage-view-seg0").expect("the switch's Tokens");
        cx.simulate_click(tab.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        let card = at(cx, "usage-chart-card").expect("the tokens chart's card");
        assert!(at(cx, "usage-range-seg2").is_some() && at(cx, "usage-card").is_some(), "the range switch and the chart");
        assert!(at(cx, "usage-total").is_none(), "no total glued over the chart");
        let used = cx.update(|_, cx| {
            let s = super::super::state(cx);
            tokens_panel(&s, cx).1
        });
        assert!(at(cx, &format!("usage-stat-tokens:{used}")).is_some(), "the Tokens card says the chart's total, {used}");
        // Contract change (walk r6, 12: the bars were "so un-well made"): the chart's points, where it had bars.
        assert!(at(cx, "usage-point-0").is_some(), "its points");
        for p in ["claude", "codex", "antigravity"] {
            assert!(at(cx, &format!("usage-chip-{p}")).is_some(), "{p} is in the legend");
        }
        assert!(at(cx, "usage-row-0").expect("the table").top() >= card.bottom(), "the chart above the table");
        // Contract change ("should be 7 days, 30 days, 90 days"): the third range is 90 days, where it was twelve
        // monthly bars; its ninety days go by week, thirteen points ("the chart within the last 90 days doesn't even
        // show up" when it drew a bar a day).
        let quarter = at(cx, "usage-range-seg2").unwrap();
        cx.simulate_click(quarter.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(at(cx, "usage-point-12").is_some() && at(cx, "usage-point-13").is_none(), "ninety days by week");
    }

    /// Walk r6, Max on Usage: "stuff like cost I don't care about... it's just not relevant for me nor for the users";
    /// then on 402, its type too loud: Settings' card system is "a billion times better". Usage's table is Settings':
    /// Name, Tokens and Last used, no cost column, no colour dot beside a model (the chart's legend says the colours),
    /// and no word of the page's switch is a cost.
    #[gpui::test]
    fn usage_lists_settings_table_with_no_cost_and_no_dots(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::Usage), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1200.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("usage-row-0").is_some() && cx.debug_bounds("usage-head-1").is_some(), "Settings' table, its Tokens head");
        assert!(cx.debug_bounds("usage-head-3").is_none() && cx.debug_bounds("usage-model-dot-0").is_none(), "three columns, no dots");
        let heads: Vec<&str> = crate::pages::settings::system::USE_COLS.iter().map(|c| c.1).collect();
        assert_eq!(heads, ["Name", "Tokens", "Last used"]);
        assert!(VIEWS.iter().all(|v| !v.contains("Cost") && !v.contains("Spend")), "{VIEWS:?}");
    }

    /// Contract change (walk r6, Max on Usage: "stuff like cost I don't care about... it's just not relevant for me nor
    /// for the users"; was: Billing's only door was the popover's footer, and Usage kept it). Billing was plans and
    /// money, so the page is gone and Usage's row is the switch, Tokens | Limits, and the refresh: no third view and
    /// no link under Billing's old id.
    #[gpui::test]
    fn usage_has_no_billing_door(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::Usage), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("usage-views").is_some() && cx.debug_bounds("usage-view-seg1").is_some(), "the switch draws");
        assert!(cx.debug_bounds("usage-view-seg2").is_none(), "two views, no third");
        assert!(cx.debug_bounds("usage-billing").is_none(), "no Billing on Usage");
    }

    /// Runs read with their thousands grouped ("2,347", where 402's table said "2347"), in the head's Runs card.
    #[gpui::test]
    fn the_runs_card_groups_its_thousands(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(super::super::scene(super::super::Preset::UsageQuarter), nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        cx.run_until_parked();
        let runs: u32 = cx.update(|_, cx| super::super::state(cx).spend().models.iter().map(|m| m.runs).sum());
        assert!(runs >= 1000, "control: the sample's 90 days pass a thousand runs ({runs})");
        let sel = format!("usage-stat-runs:{}", super::super::data::grouped(runs as u64));
        assert!(sel.contains(','), "{sel}");
        assert!(cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).is_some(), "{sel} drawn");
    }

    #[test]
    fn token_bars_count_every_provider_per_day() {
        use nova_data::jiff;
        let today = jiff::civil::date(2026, 11, 27);
        let rows = vec![("2026-11-27".to_string(), "claude".to_string(), 100u64), ("2026-11-27".into(), "antigravity".into(), 40), ("2026-11-26".into(), "claude".into(), 7)];
        let bars = token_bars(Range::Week, today, &rows);
        assert_eq!(bars.len(), 7);
        assert_eq!(bars[6].1, vec![("claude".to_string(), 100), ("antigravity".to_string(), 40)]);
        assert_eq!(bars[5].1, vec![("claude".to_string(), 7)]);
        assert!(bars[0].1.is_empty());
        let quarter = token_bars(Range::Quarter, today, &rows);
        assert_eq!(quarter.len(), 90);
        assert_eq!((quarter[89].1.clone(), quarter[88].1.clone()), (vec![("claude".to_string(), 100), ("antigravity".to_string(), 40)], vec![("claude".to_string(), 7)]));
    }
}
