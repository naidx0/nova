//! Home's view models and the fixtures they come from (401-406). The shapes follow core's Home back
//! ends (`home_overview`, `waiting_list`, `waiting_history`, the control settings) and the usage
//! store; [`source`] picks the fixtures for scenes, nothing for `SEQUENCE_EMPTY`, and the person's
//! store in the running app (`real.rs`).

use gpui::SharedString;
use nova_kit::icons::Mark;

use super::platform::{empty_workspace, this_device};
use super::ui::Who;

/// GAPS `home_overview`.
#[derive(Clone, Debug, PartialEq)]
pub struct Overview {
    pub running: u32,
    pub pilots_running: u32,
    pub done_today: u32,
    pub merged_today: u32,
    /// `None`: the usage store could not be read.
    pub spend_today_usd: Option<f64>,
    pub open_goals: u32,
    pub due_soon: SharedString,
}

/// One action on a waiting item (GAPS `waiting_list` `actions`).
#[derive(Clone, Debug, PartialEq)]
pub struct WaitAction {
    pub id: SharedString,
    pub label: SharedString,
    pub primary: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitKind {
    Approval,
    Merge,
    Draft,
    /// A chat, routine question, pilot's proposal, ticket or failed automation (core's other kinds).
    Other,
}

/// GAPS `waiting_list` item.
#[derive(Clone, Debug, PartialEq)]
pub struct WaitItem {
    pub id: SharedString,
    pub kind: WaitKind,
    pub pilot: Who,
    pub title: SharedString,
    /// Where it was asked and how long ago: "#site-launch, 12m ago".
    pub at: SharedString,
    pub actions: Vec<WaitAction>,
    /// The store's full reason, shown on hover ("In checking 85 h, past 1 h 15 min").
    pub hint: Option<SharedString>,
    /// The whole text when the title is cut from a longer body (a pasted message): the row's detail shows it.
    pub body: Option<SharedString>,
    /// The trend a Pilot last showed in the ask's thread (`Api::ask_trend`): the deck card draws it under the ask.
    pub trend: Option<serde_json::Value>,
}

impl WaitItem {
    /// A friend's workspace invite ("ws:<invite>"): its yes is a join, held as a linked computer's Allow is, and its
    /// card says the ask and then the notice the yes is given to, with no name line of its own.
    pub fn is_invite(&self) -> bool {
        self.id.starts_with("ws:")
    }
}

/// GAPS `waiting_history` item.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub pilot: Who,
    pub title: String,
    pub answer: String,
    /// The whole text when the title is cut from a longer one.
    pub body: Option<String>,
}

/// GAPS `pilots_status`.
#[derive(Clone, Debug, PartialEq)]
pub struct PilotStatus {
    pub who: Who,
    pub task: Option<SharedString>,
    pub model: Option<SharedString>,
    pub meta: Option<SharedString>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Laptop,
    MacMini,
    Cloud,
}

/// GAPS `sandboxes_list`.
#[derive(Clone, Debug, PartialEq)]
pub struct Sandbox {
    pub device: Device,
    pub name: SharedString,
    pub ready: bool,
    pub status: SharedString,
    pub meta: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Range {
    Week,
    #[default]
    Month,
    Quarter,
}

impl Range {
    pub const ALL: [Range; 3] = [Range::Week, Range::Month, Range::Quarter];
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|r| *r == self).unwrap_or(1)
    }

    /// The range switch's word (was "Last 7 days", Month, Year).
    pub fn word(self) -> &'static str {
        match self {
            Range::Week => "7 days",
            Range::Month => "30 days",
            Range::Quarter => "90 days",
        }
    }

    /// How many days the range counts back, today included.
    pub fn days(self) -> i64 {
        match self {
            Range::Week => 7,
            Range::Month => 30,
            Range::Quarter => 90,
        }
    }
}

/// GAPS `usage_series { range, by: "day" }`: one bar per point.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub total_usd: f64,
    pub points: Vec<(SharedString, f64)>,
    /// The bar drawn in text-1 (today).
    pub highlight: Option<usize>,
    /// Each point's spend by model, `(model, usd)`, so the bars say which model spent what. Empty
    /// when the split is not known: the bars are then the accent.
    pub parts: Vec<Vec<(SharedString, f64)>>,
    /// Runs, tokens and spend per model over this range (T82: By model follows the range on screen).
    pub models: Vec<ModelUsage>,
}

/// GAPS `usage_by_model` row (seq-usage `AgentRow` plus `runs`).
#[derive(Clone, Debug, PartialEq)]
pub struct ModelUsage {
    pub model: SharedString,
    pub runs: u32,
    pub tokens: u64,
    pub spend_usd: f64,
    /// Whether any of its turns had a price; a model with none reads "Price unknown", not $0.
    pub priced: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocKind {
    Canvas,
    Sheet,
    Spec,
    Deck,
    Tool,
    Doc,
    /// A published HTML page (a Factory board, a status page): it opens rendered in the preview, never as text.
    Page,
}

/// GAPS `docs_list` row.
#[derive(Clone, Debug, PartialEq)]
pub struct DocRow {
    /// The store's id (`artifact:<thread>:<key>` or `canvas:<id>`): the preview reads its content by it.
    pub id: SharedString,
    pub kind: DocKind,
    pub name: SharedString,
    /// "#site-launch", "signup-form", "DM, Lead".
    pub chat: SharedString,
    pub by: Who,
    pub edited: SharedString,
    /// Where the row opens: the chat or DM it was written in; none for a canvas note.
    pub to: Option<nova_shell::Route>,
    /// Its first lines (`DocItem.preview`): the page its library card draws; empty draws the kind's glyph.
    pub preview: SharedString,
}

impl DocRow {
    /// The route the row opens, if it opens one.
    pub fn target(&self) -> Option<nova_shell::Route> {
        self.to.clone()
    }
}

/// A sample row's route: its channel, or the DM it came from.
fn sample_to(chat: &str) -> Option<nova_shell::Route> {
    Some(if let Some(name) = chat.strip_prefix('#') {
        nova_shell::Route::Channel(name.to_string().into())
    } else if let Some(who) = chat.strip_prefix("DM, ") {
        nova_shell::Route::Dm(who.to_string().into())
    } else {
        nova_shell::Route::Channel(MAIN_CHANNEL.into())
    })
}

/// What Home reads: the fixtures, nothing, or the person's store (read once per change, `real.rs`).
pub trait HomeSource {
    fn overview(&self) -> Overview;
    fn waiting(&self) -> Vec<WaitItem>;
    fn asked(&self) -> Vec<Asked>;
    fn pilots(&self) -> Vec<PilotStatus>;
    fn sandboxes(&self) -> Vec<Sandbox>;
    fn series(&self, range: Range) -> Series;
    fn by_model(&self) -> Vec<ModelUsage>;
    fn docs(&self) -> Vec<DocRow>;
    /// 777: the plan limits Home > Usage shows (the scenes' sample accounts; nothing when nothing is connected).
    fn plans(&self) -> Vec<crate::pages::foundations::usage_corner::Entry> {
        Vec::new()
    }
}

/// The sample workspace's main channel (the sidebar's first; fixtures.rs).
pub const MAIN_CHANNEL: &str = "site-launch";

pub struct Fixtures;

/// Nothing connected yet: no pilots, runs, docs or spend; only this device to run on.
pub struct Empty;

/// The scene source: nothing for `SEQUENCE_EMPTY`, else the reference fixtures.
pub fn sample() -> &'static dyn HomeSource {
    if empty_workspace() {
        &Empty
    } else {
        &Fixtures
    }
}

impl HomeSource for Empty {
    fn overview(&self) -> Overview {
        Overview { running: 0, pilots_running: 0, done_today: 0, merged_today: 0, spend_today_usd: Some(0.0), open_goals: 0, due_soon: "None due".into() }
    }
    fn waiting(&self) -> Vec<WaitItem> {
        Vec::new()
    }
    fn asked(&self) -> Vec<Asked> {
        Vec::new()
    }
    fn pilots(&self) -> Vec<PilotStatus> {
        Vec::new()
    }
    fn sandboxes(&self) -> Vec<Sandbox> {
        vec![Sandbox { device: Device::Laptop, name: this_device().into(), ready: true, status: "Ready".into(), meta: "No runs".into() }]
    }
    fn series(&self, _range: Range) -> Series {
        Series { total_usd: 0.0, points: Vec::new(), highlight: None, parts: Vec::new(), models: Vec::new() }
    }
    fn by_model(&self) -> Vec<ModelUsage> {
        Vec::new()
    }
    fn docs(&self) -> Vec<DocRow> {
        Vec::new()
    }
}

fn act(id: &'static str, label: &'static str, primary: bool) -> WaitAction {
    WaitAction { id: id.into(), label: label.into(), primary }
}

impl HomeSource for Fixtures {
    fn plans(&self) -> Vec<crate::pages::foundations::usage_corner::Entry> {
        crate::pages::foundations::usage_corner::sample_entries()
    }
    fn overview(&self) -> Overview {
        Overview { running: 3, pilots_running: 2, done_today: 14, merged_today: 6, spend_today_usd: Some(9.40), open_goals: 4, due_soon: "1 due Fri".into() }
    }

    fn waiting(&self) -> Vec<WaitItem> {
        vec![
            WaitItem {
                id: "post".into(),
                kind: WaitKind::Approval,
                pilot: Who::Pilot(Mark::Lead),
                title: "Publish the launch blog post".into(),
                at: "#site-launch, 12m ago".into(),
                hint: None,
                trend: None,
                body: None,
                actions: vec![act("decline", "Decline", false), act("approve", "Approve", true)],
            },
            // The board's Needs you ticket waits here too (core `waiting` counts tickets): the same "Image
            // compression" card the board shows, with its own way in — so tab, badge and column tell one story.
            WaitItem {
                id: "ticket:105".into(),
                kind: WaitKind::Other,
                pilot: Who::Pilot(Mark::Shipper),
                title: "Image compression".into(),
                at: "Website launch, waiting 2d".into(),
                hint: None,
                trend: None,
                body: None,
                actions: vec![act("review", "Review", true)],
            },
            WaitItem {
                id: "press".into(),
                kind: WaitKind::Draft,
                pilot: Who::Pilot(Mark::Scout),
                title: "Reply to a press question".into(),
                at: "hello@example.com, 1h ago".into(),
                hint: None,
                trend: None,
                body: None,
                actions: vec![act("open", "Open", false), act("send", "Send draft", true)],
            },
        ]
    }

    fn asked(&self) -> Vec<Asked> {
        vec![
            Asked { pilot: Who::Pilot(Mark::Lead), title: "Which hero image?".into(), answer: "Answered, the second".into(), body: None },
            Asked { pilot: Who::Pilot(Mark::Shipper), title: "Use Docker for tests?".into(), answer: "Answered, yes".into(), body: None },
        ]
    }

    fn pilots(&self) -> Vec<PilotStatus> {
        vec![
            PilotStatus { who: Who::Pilot(Mark::Lead), task: Some("Building the signup form".into()), model: Some("Composer 2".into()), meta: Some("12m".into()) },
            PilotStatus { who: Who::Pilot(Mark::Scout), task: Some("Watching 4 site pages".into()), model: Some("Sonnet 5.5".into()), meta: Some("Daily".into()) },
            PilotStatus { who: Who::Pilot(Mark::Shipper), task: None, model: None, meta: None },
        ]
    }

    fn sandboxes(&self) -> Vec<Sandbox> {
        vec![
            Sandbox { device: Device::Laptop, name: this_device().into(), ready: true, status: "Ready".into(), meta: "2 runs".into() },
            Sandbox { device: Device::MacMini, name: "Mac mini".into(), ready: true, status: "Ready".into(), meta: "1 run".into() },
            Sandbox { device: Device::Cloud, name: "Cloud".into(), ready: false, status: "Needs setup".into(), meta: "No runs".into() },
        ]
        .into_iter()
        .filter(|s| s.device != Device::Cloud || crate::chat::view::cloud_offered())
        .collect()
    }

    fn series(&self, range: Range) -> Series {
        let s = self.series_totals(range);
        let base = self.by_model();
        let parts = sample_parts(&s.points, &base);
        let models = sample_models(&parts, &base);
        Series { parts, models, ..s }
    }

    fn by_model(&self) -> Vec<ModelUsage> {
        Fixtures::models()
    }

    fn docs(&self) -> Vec<DocRow> {
        Fixtures::sample_docs()
    }
}

impl Fixtures {
    fn series_totals(&self, range: Range) -> Series {
        let parts = Vec::new();
        match range {
            // Every range's total is what its days add to (the week once said $61 over $91 of days).
            Range::Week => {
                let points: Vec<(SharedString, f64)> = vec![("Mon".into(), 11.3), ("Tue".into(), 16.0), ("Wed".into(), 19.9), ("Thu".into(), 13.5), ("Fri".into(), 18.2), ("Sat".into(), 5.4), ("Sun".into(), 7.1)];
                Series { total_usd: points.iter().map(|p| p.1).sum(), points, highlight: Some(2), parts, models: Vec::new() }
            }
            // The whole month, as the data layer reads it (`real::series`: the last 30 days, each labelled by its day of
            // the month, today last and highlighted). 402 drew 14 (the Month range showed only 14 days).
            Range::Month => {
                const DAYS: [f64; 30] = [8.2, 12.7, 10.4, 17.2, 14.9, 3.2, 4.9, 11.3, 16.0, 19.9, 13.5, 18.2, 5.4, 7.1, 9.6, 13.8, 11.9, 15.4, 16.7, 4.1, 3.6, 10.8, 14.2, 12.5, 18.9, 15.1, 6.2, 5.0, 9.9, 13.1];
                let points: Vec<(SharedString, f64)> = DAYS.iter().enumerate().map(|(i, v)| (SharedString::from((i + 1).to_string()), *v)).collect();
                Series { total_usd: DAYS.iter().sum::<f64>(), highlight: Some(points.len() - 1), points, parts: Vec::new(), models: Vec::new() }
            }
            // Ninety days, three runs of the Month's, today last and highlighted.
            Range::Quarter => {
                let month = self.series_totals(Range::Month).points;
                let points: Vec<(SharedString, f64)> = (0..3).flat_map(|_| month.iter().map(|p| p.1)).enumerate().map(|(i, v)| (SharedString::from(((i % 30) + 1).to_string()), v)).collect();
                Series { total_usd: points.iter().map(|p| p.1).sum::<f64>(), highlight: Some(points.len() - 1), points, parts: Vec::new(), models: Vec::new() }
            }
        }
    }

    fn models() -> Vec<ModelUsage> {
        vec![
            ModelUsage { model: "Composer 2".into(), runs: 420, tokens: 14_100_000, spend_usd: 62.0, priced: true },
            ModelUsage { model: "Sonnet 5.5".into(), runs: 388, tokens: 12_800_000, spend_usd: 54.0, priced: true },
            ModelUsage { model: "GPT-6 Luna".into(), runs: 260, tokens: 9_200_000, spend_usd: 41.0, priced: true },
            ModelUsage { model: "Grok 4".into(), runs: 172, tokens: 5_100_000, spend_usd: 27.0, priced: true },
        ]
    }

    fn sample_docs() -> Vec<DocRow> {
        vec![
            DocRow { id: "".into(), kind: DocKind::Canvas, name: "Launch brief".into(), chat: "#site-launch".into(), by: Who::Pilot(Mark::Lead), edited: "2m ago".into(), to: sample_to("#site-launch"), preview: "Launch brief\nShip the new site on Friday at 9 am.\nScout has the copy by Thursday.\nRisks: the signup form, page speed on phones.".into() },
            DocRow { id: "".into(), kind: DocKind::Sheet, name: "Launch checklist".into(), chat: "#site-launch".into(), by: Who::Pilot(Mark::Shipper), edited: "1h ago".into(), to: sample_to("#site-launch"), preview: "Step, Owner, Status\nDNS switch, Shipper, Done\nSignup form, Composer 2, In review\nPage speed under 2s, Lead, To do".into() },
            DocRow { id: "".into(), kind: DocKind::Spec, name: "Signup form spec".into(), chat: "signup-form".into(), by: Who::Agent("Composer 2".into()), edited: "3h ago".into(), to: sample_to("signup-form"), preview: "Signup form\nEmail and password on one step.\nAn error sits under the field it is about.\nThe welcome email goes out within a minute.".into() },
            DocRow { id: "".into(), kind: DocKind::Deck, name: "Launch deck".into(), chat: "#launch-film".into(), by: Who::Pilot(Mark::Lead), edited: "Yesterday".into(), to: sample_to("#launch-film"), preview: "Launch film\n1. Why we built it\n2. What it does in one minute\n3. Pricing and the free tier".into() },
            DocRow { id: "".into(), kind: DocKind::Tool, name: "Page speed checker".into(), chat: "DM, Lead".into(), by: Who::Pilot(Mark::Lead), edited: "Yesterday".into(), to: sample_to("DM, Lead"), preview: "Page speed checker\nPaste an address and see how fast it loads on a phone.\nFlags any image over 200 KB.".into() },
            DocRow { id: "".into(), kind: DocKind::Doc, name: "App store listing".into(), chat: "#release-notes".into(), by: Who::Pilot(Mark::Scout), edited: "Nov 1".into(), to: sample_to("#release-notes"), preview: "Sequence\nA team of Pilots that does the work while you rest.\nNew: shared chats and a calmer Home.".into() },
            DocRow { id: "".into(), kind: DocKind::Canvas, name: "Q4 roadmap".into(), chat: "#factory-rules".into(), by: Who::me(), edited: "Oct 30".into(), to: sample_to("#factory-rules"), preview: "Q4 roadmap\nOctober: shared chats\nNovember: the Docs library\nDecember: version 1.0".into() },
        ]
    }
}

/// The sample's bars split by model: each point by the models' month shares, nudged per day so the stacks differ.
pub fn sample_parts(points: &[(SharedString, f64)], models: &[ModelUsage]) -> Vec<Vec<(SharedString, f64)>> {
    points
        .iter()
        .enumerate()
        .map(|(i, (_, total))| {
            let w: Vec<f64> = models.iter().enumerate().map(|(k, m)| m.spend_usd * (1.0 + 0.35 * (((i * 3 + k * 5) % 7) as f64 / 6.0 - 0.5))).collect();
            let sum: f64 = w.iter().sum::<f64>().max(1e-9);
            models.iter().zip(w).map(|(m, x)| (m.model.clone(), total * x / sum)).collect()
        })
        .collect()
}

/// Usage at its largest (to check the spacing however big the
/// numbers get): $12,345.67 over 30 days with one day near $1,000, 1,234 runs and 1.2B tokens.
pub fn stress_month() -> (Series, Vec<ModelUsage>) {
    let month = Fixtures.series_totals(Range::Month);
    let (spike, peak, target) = (24usize, 960.0, 12_345.67);
    let rest: f64 = month.points.iter().enumerate().filter(|(i, _)| *i != spike).map(|(_, p)| p.1).sum();
    let k = (target - peak) / rest;
    let points: Vec<(SharedString, f64)> = month.points.iter().enumerate().map(|(i, p)| (p.0.clone(), if i == spike { peak } else { p.1 * k })).collect();
    let base = Fixtures::models();
    let parts = sample_parts(&points, &base);
    let runs = [400u32, 350, 300, 184];
    let tokens = [420_000_000u64, 360_000_000, 270_000_000, 150_000_000];
    let models: Vec<ModelUsage> = base
        .iter()
        .zip(runs.iter().zip(tokens))
        .map(|(m, (r, t))| ModelUsage { model: m.model.clone(), runs: *r, tokens: t, spend_usd: parts.iter().flatten().filter(|p| p.0 == m.model).map(|p| p.1).sum(), priced: true })
        .collect();
    let total_usd = points.iter().map(|p| p.1).sum();
    (Series { total_usd, highlight: Some(points.len() - 1), points, parts, models: models.clone() }, models)
}

/// The sample's per-model rows for a range: each model's spend is what its parts of the bars add to; runs and tokens
/// scale with it from the 30-day `base`.
pub fn sample_models(parts: &[Vec<(SharedString, f64)>], base: &[ModelUsage]) -> Vec<ModelUsage> {
    base.iter()
        .map(|m| {
            let usd: f64 = parts.iter().flatten().filter(|p| p.0 == m.model).map(|p| p.1).sum();
            let k = usd / m.spend_usd.max(1e-9);
            ModelUsage { model: m.model.clone(), runs: (m.runs as f64 * k).round() as u32, tokens: (m.tokens as f64 * k) as u64, spend_usd: usd, priced: m.priced }
        })
        .collect()
}

/// "14.1M", "5.1M", "980K", "13.7B".
/// A count with its thousands grouped ("1,234").
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn tokens(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.1}B", n as f64 / 1e9)
    } else if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1e6)
    } else if n >= 1_000 {
        format!("{:.0}K", n as f64 / 1e3)
    } else {
        n.to_string()
    }
}

/// "$62", "$9.40", "$1,712"; a thousand or more reads in whole dollars ("$4,301").
pub fn usd(v: f64) -> String {
    let v = if v >= 1000.0 { v.round() } else { v };
    if v.fract().abs() < 1e-9 {
        let digits = (v as i64).to_string();
        let mut out = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(c);
        }
        format!("${out}")
    } else {
        format!("${v:.2}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_and_tokens_read_like_the_reference() {
        assert_eq!(usd(62.0), "$62");
        assert_eq!(usd(9.4), "$9.40");
        assert_eq!(usd(1712.0), "$1,712");
        assert_eq!(tokens(14_100_000), "14.1M");
        assert_eq!(tokens(5_100_000), "5.1M");
        assert_eq!(tokens(980_000), "980K");
        assert_eq!(tokens(13_744_300_000), "13.7B");
        assert_eq!(usd(4300.66), "$4,301");
        assert_eq!(usd(12_345.0), "$12,345");
        assert_eq!(usd(1_234_567.0), "$1,234,567");
    }

    #[test]
    fn every_range_has_bars_and_a_highlight_inside_them() {
        for r in Range::ALL {
            let s = Fixtures.series(r);
            assert!(!s.points.is_empty(), "{r:?}");
            assert!(s.highlight.is_none_or(|h| h < s.points.len()), "{r:?}");
        }
        // The sample's Month is the data layer's Month: the whole 30 days, labelled as the store's are.
        let today = nova_data::jiff::civil::date(2026, 11, 30);
        let real = super::super::real::series(Range::Month, today, &[]);
        let sample = Fixtures.series(Range::Month);
        assert_eq!(sample.points.len(), real.points.len(), "the whole month, not 14 days");
        assert!(sample.points.len() >= 30);
        let labels = |s: &Series| s.points.iter().map(|p| p.0.to_string()).collect::<Vec<_>>();
        assert_eq!(labels(&sample), labels(&real), "day-of-month labels, as the store's");
        assert_eq!(sample.highlight, real.highlight, "today last and highlighted");
    }

    #[test]
    fn doc_rows_open_their_chat() {
        let docs = Fixtures.docs();
        assert_eq!(docs[0].target(), Some(nova_shell::Route::Channel("site-launch".into())));
        assert_eq!(docs[4].target(), Some(nova_shell::Route::Dm("Lead".into())));
    }

    #[test]
    fn nothing_connected_reads_as_empty() {
        let e = Empty;
        assert!(e.waiting().is_empty() && e.asked().is_empty() && e.pilots().is_empty() && e.docs().is_empty() && e.by_model().is_empty());
        for r in Range::ALL {
            assert!(e.series(r).points.is_empty() && e.series(r).highlight.is_none());
        }
        assert_eq!(e.sandboxes().len(), 1, "this device is always there to run on");
        assert_eq!(e.overview().spend_today_usd, Some(0.0));
    }

    #[test]
    fn sample_content_is_neutral() {
        let f = Fixtures;
        let mut words: Vec<String> = f.waiting().iter().flat_map(|w| [w.title.to_string(), w.at.to_string()]).collect();
        words.extend(f.asked().iter().map(|a| a.title.clone()));
        words.extend(f.docs().iter().flat_map(|d| [d.name.to_string(), d.chat.to_string()]));
        words.extend(f.pilots().iter().filter_map(|c| c.task.as_ref().map(|t| t.to_string())));
        words.extend(f.sandboxes().iter().map(|s| s.name.to_string()));
        assert!(words.len() > 20);
        for w in &words {
            for banned in crate::pages::home::platform::BANNED {
                assert!(!w.contains(banned), "{w} has {banned}");
            }
        }
    }
}
