//! Factory's view models and fixtures (501-507). `Status` is core's ticket status
//! (`crates/core/src/tickets.rs`, with `later`); `Column` is the design's five columns; `Ticket` is
//! core's ticket with its board card's column, check and needs-you item. Scenes read the fixtures,
//! `SEQUENCE_EMPTY` nothing, and the running app the person's factory store (`real.rs`).

use gpui::SharedString;
use nova_kit::icons::Mark;

use crate::pages::home::platform::{clock, empty_workspace};
use crate::pages::home::ui::Who;

/// The provider behind a model or agent name as tickets and usage store it ("sonnet-5.5 high", "gpt-6-luna",
/// "claude-opus-5-5", "codex"), for its logo: the kit's map first (`nova_kit::catalog::provider_of`), then the
/// looser words the store's free-text names use ("luna", "sol", "llama").
pub fn provider_of(model: &str) -> Option<nova_kit::catalog::Provider> {
    use nova_kit::catalog::Provider;
    if let Some(p) = nova_kit::catalog::provider_of(model) {
        return Some(p);
    }
    let m = model.trim().to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| m.contains(w));
    if m.is_empty() {
        None
    } else if has(&["claude", "opus", "sonnet", "haiku", "fable", "anthropic"]) {
        Some(Provider::Anthropic)
    } else if has(&["gpt", "codex", "openai", "o3", "o4-", "luna", "sol"]) {
        Some(Provider::OpenAI)
    } else if has(&["grok", "xai"]) {
        Some(Provider::Xai)
    } else if has(&["gemini", "google"]) {
        Some(Provider::Google)
    } else if has(&["composer", "cursor"]) {
        Some(Provider::Cursor)
    } else if has(&["kimi", "deepseek", "qwen", "llama"]) {
        Some(Provider::Other)
    } else {
        None
    }
}

/// Core's `tickets::Status` plus `Later` (GAPS 2.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Later,
    Queued,
    Planning,
    Building,
    Checking,
    Gates,
    Review,
    Done,
    Failed,
    NeedsPerson,
}

impl Status {
    pub const ALL: [Status; 10] = [
        Status::Later,
        Status::Queued,
        Status::Planning,
        Status::Building,
        Status::Checking,
        Status::Gates,
        Status::Review,
        Status::Done,
        Status::Failed,
        Status::NeedsPerson,
    ];
}

/// The board's columns (GAPS 2.8: queued, running, checking, needs, done).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Column {
    Queued,
    Running,
    Checking,
    Needs,
    Done,
}

impl Column {
    pub const ALL: [Column; 5] = [Column::Queued, Column::Running, Column::Checking, Column::Needs, Column::Done];

    /// GAPS 2.8: running = planning + building, checking = checking + gates + review, needs =
    /// needs-person + failed. Later tickets are not on the board.
    pub fn of(s: Status) -> Option<Column> {
        match s {
            Status::Later => None,
            Status::Queued => Some(Column::Queued),
            Status::Planning | Status::Building => Some(Column::Running),
            Status::Checking | Status::Gates | Status::Review => Some(Column::Checking),
            Status::NeedsPerson | Status::Failed => Some(Column::Needs),
            Status::Done => Some(Column::Done),
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            // Good Company BRAND 11: the five stations of the line.
            Column::Queued => "Plan",
            Column::Running => "Build",
            Column::Checking => "Checks",
            Column::Needs => "Review",
            Column::Done => "Shipped",
        }
    }

    /// How long a card sits in this column before it asks for a look: a run past the core's stuck badge (45 min), a
    /// check past its stuck rule (1 h 15 min), work that has waited a day for a builder or for the person. Done never.
    pub fn stale_after(self) -> Option<i64> {
        match self {
            Column::Queued | Column::Needs => Some(24 * 60 * MIN),
            Column::Running => Some(45 * MIN),
            Column::Checking => Some(nova_data::sequence_core::factory::STUCK_AFTER_MS),
            Column::Done => None,
        }
    }
}

const MIN: i64 = 60_000;

/// The sample board's frozen clock (Nov 11 2026, 15:00 UTC): scenes draw the same ages every time.
pub const SAMPLE_NOW: i64 = 1_794_409_200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckState {
    Passed,
    Running,
    Waiting,
    Failed,
}

/// One done-when line (core `checks` with its latest gate run).
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub name: SharedString,
    pub state: CheckState,
}

/// One step of a run (505), from the thread's step events.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub text: SharedString,
    /// "3 files", "+84 -12", "42 passed" (mono).
    pub meta: Option<SharedString>,
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub took: SharedString,
    pub steps: Vec<Step>,
    /// The ticket's failed rounds (587): 0 or 1 stays quiet on the line.
    pub rounds: u32,
    /// Its recorded spend when the ticket knows it; never drawn as 0.
    pub cost: Option<f64>,
}

impl Run {
    /// The run line under the steps (587): the time, then "N rounds" and "X.XX USD" when the ticket has them.
    pub fn line(&self) -> SharedString {
        let mut s = self.took.to_string();
        if self.rounds > 1 {
            s += &format!(", {} rounds", self.rounds);
        }
        if let Some(c) = self.cost {
            s += &format!(", {c:.2} USD");
        }
        s.into()
    }
}

/// A ticket conversation message (504; GAPS `ticket_thread`).
#[derive(Clone, Debug, PartialEq)]
pub struct Msg {
    pub who: Who,
    pub at: String,
    pub text: SharedString,
}

/// A failed check's output (506; GAPS `gate_run_output`, bounded and redacted).
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub check: SharedString,
    pub lines: Vec<SharedString>,
}

/// What a ticket that needs the person asks: the store's reason and its one action (id, label), if it has one.
#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    pub reason: SharedString,
    pub action: Option<(SharedString, SharedString)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    Low,
    Med,
    High,
}

impl Priority {
    pub fn word(self) -> &'static str {
        match self {
            Priority::Low => "Low",
            Priority::Med => "Medium",
            Priority::High => "High",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ticket {
    pub id: i64,
    pub title: SharedString,
    /// The person's words (GAPS: `prompt`).
    pub prompt: SharedString,
    /// The pilot's spec (core `spec`) and who wrote it (GAPS `spec_by`).
    pub spec: SharedString,
    pub spec_by: Who,
    /// Its one worker: a Pilot, or a model (core `worker`), never both.
    pub worker: Worker,
    pub status: Status,
    pub priority: Priority,
    pub added_by: Who,
    pub added: SharedString,
    pub checks: Vec<Check>,
    pub run: Option<Run>,
    pub conversation: Vec<Msg>,
    pub output: Option<Output>,
    /// Files changed on its branch (507 "3 files changed").
    pub files: u32,
    /// The store's column (a failed check or a stuck ticket needs the person whatever its status); `None` derives it
    /// from the status.
    pub board: Option<Column>,
    /// The person's store: what it needs from them.
    pub need: Option<Need>,
    /// The person's store: the gate run of its failed latest check (506 reads its output).
    pub last_check: Option<i64>,
    /// The person's store: its conversation thread, once known (Open thread, View changes).
    pub thread: Option<i64>,
    /// The person's store: Merge applies (it waits on the person and names its branch and repository).
    pub mergeable: bool,
    /// The person's store: its branch and commits ("Branch fix/footer", "Commit e0e0345"), the changes it names.
    pub links: Vec<SharedString>,
    /// The person who asked for it and the Pilot that planned it (T31: never just "sent from" an account).
    pub asked_by: Option<SharedString>,
    pub planned_by: Option<SharedString>,
    /// When it entered its column (store ms); `None` draws no age, never a guess (rule 5).
    pub since: Option<i64>,
}

/// Who works a ticket: "Pilot X" or "Model Y", never both. Both are a provider with a model behind
/// them; a Pilot's model lives in its profile.
#[derive(Clone, Debug, PartialEq)]
pub enum Worker {
    Pilot(Who),
    /// The model's display name (its provider's logo draws beside it).
    Model(SharedString),
}

impl Worker {
    /// What the card and header say: "Pilot Ada" or "Model Opus 4.5".
    pub fn words(&self) -> String {
        match self {
            Worker::Pilot(w) => format!("Pilot {}", w.name()),
            Worker::Model(m) => format!("Model {m}"),
        }
    }

    /// The model a follow-up composer shows: only a plain model's (a Pilot's is in its profile).
    pub fn model(&self) -> Option<SharedString> {
        match self {
            // A role or Unassigned names no model.
            Worker::Model(m) if provider_of(m).is_some() => Some(m.clone()),
            _ => None,
        }
    }

    /// Who answers in the ticket's conversation.
    pub fn who(&self) -> Who {
        match self {
            Worker::Pilot(w) => w.clone(),
            Worker::Model(m) => Who::Agent(m.clone()),
        }
    }
}

/// What a card's status line and the ticket header say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Waiting,
    Running,
    Checks { passed: usize, total: usize },
    ChecksFailed,
    ApproveMerge,
    Failed,
    Merged,
    Later,
    /// The person's store: the line stopped for the person (stuck, or asked).
    NeedsYou,
}

impl Ticket {
    /// "Asked by Ana, planned by Lead" (T31), or as much of it as is known.
    pub fn origin(&self) -> Option<String> {
        match (&self.asked_by, &self.planned_by) {
            (Some(a), Some(p)) => Some(format!("Asked by {a}, planned by {p}")),
            (Some(a), None) => Some(format!("Asked by {a}")),
            (None, Some(p)) => Some(format!("Planned by {p}")),
            (None, None) => None,
        }
    }

    pub fn column(&self) -> Option<Column> {
        if self.status == Status::Later {
            return None;
        }
        self.board.or(Column::of(self.status))
    }

    /// How long it has been in its column at `now`, short ("12m", "3h", "2d"), and whether that is past the column's
    /// threshold. None on Done, off the board, or with no entered-at time. A clock behind the store reads "now".
    pub fn age(&self, now: i64) -> Option<(String, bool)> {
        let limit = self.column()?.stale_after()?;
        let since = self.since?;
        Some((crate::pages::home::backend::age(since, now), now - since > limit))
    }

    pub fn passed(&self) -> usize {
        self.checks.iter().filter(|c| c.state == CheckState::Passed).count()
    }

    pub fn line(&self) -> Line {
        if self.need.is_some() && !matches!(self.status, Status::Failed | Status::Done | Status::Later) {
            return Line::NeedsYou;
        }
        let failed = self.checks.iter().any(|c| c.state == CheckState::Failed);
        match self.status {
            Status::Later => Line::Later,
            Status::Queued => Line::Waiting,
            Status::Planning | Status::Building => Line::Running,
            // The card counts what passed ("2 of 3 checks"); a failure shows in the header.
            Status::Checking | Status::Gates | Status::Review => Line::Checks { passed: self.passed(), total: self.checks.len() },
            Status::NeedsPerson if failed => Line::ChecksFailed,
            Status::NeedsPerson => Line::ApproveMerge,
            Status::Failed => Line::Failed,
            Status::Done => Line::Merged,
        }
    }

    /// The header status word (503 "Running", 506 "Checks failed", 507 "Needs you").
    pub fn status_word(&self) -> String {
        let failed = self.checks.iter().any(|c| c.state == CheckState::Failed);
        if failed && !matches!(self.status, Status::Done | Status::Later | Status::Failed) {
            return "Checks failed".into();
        }
        match self.line() {
            Line::Waiting => "Waiting".into(),
            Line::Running => "Running".into(),
            Line::Checks { .. } => "Checking".into(),
            Line::ChecksFailed => "Checks failed".into(),
            Line::ApproveMerge => "Needs you".into(),
            Line::Failed => "Failed".into(),
            Line::Merged => "Merged".into(),
            Line::Later => "Later".into(),
            Line::NeedsYou => "Needs you".into(),
        }
    }
}

/// The board: each column's tickets in order (pure, for the tests).
pub fn columns(tickets: &[Ticket]) -> Vec<(Column, Vec<&Ticket>)> {
    Column::ALL.iter().map(|c| (*c, tickets.iter().filter(|t| t.column() == Some(*c)).collect())).collect()
}

/// The team at a glance (the Factory is a team orchestrating a big build, seen as an overview): every
/// Pilot, busy when it works or has a ticket on the line, then each plain model working a ticket on the line.
pub fn crew(tickets: &[Ticket], pilots: &[(Who, bool)]) -> Vec<(Worker, bool)> {
    let on_line = |w: &Worker| tickets.iter().any(|t| matches!(t.column(), Some(Column::Running | Column::Checking)) && t.worker.words() == w.words());
    let mut out: Vec<(Worker, bool)> = Vec::new();
    for (who, working) in pilots {
        let w = Worker::Pilot(who.clone());
        let busy = *working || on_line(&w);
        out.push((w, busy));
    }
    for t in tickets.iter().filter(|t| matches!(t.column(), Some(Column::Running | Column::Checking))) {
        if !out.iter().any(|(w, _)| w.words() == t.worker.words()) {
            out.push((t.worker.clone(), true));
        }
    }
    out
}

/// The Later list.
pub fn later(tickets: &[Ticket]) -> Vec<&Ticket> {
    tickets.iter().filter(|t| t.status == Status::Later).collect()
}

pub const SIGNUP_FORM: i64 = 102;

fn checks(states: [CheckState; 3]) -> Vec<Check> {
    ["Tests pass", "Lint clean", "Preview builds"].iter().zip(states).map(|(n, s)| Check { name: (*n).into(), state: s }).collect()
}

fn ticket(id: i64, title: &'static str, pilot: Mark, model: &'static str, status: Status) -> Ticket {
    // The sample's Shipper tickets run on a plain model; the others on their Pilot.
    let worker = if pilot == Mark::Shipper { Worker::Model(model.into()) } else { Worker::Pilot(Who::Pilot(pilot)) };
    Ticket {
        id,
        title: title.into(),
        prompt: "".into(),
        spec: "".into(),
        spec_by: Who::Pilot(pilot),
        worker,
        status,
        priority: Priority::Med,
        added_by: Who::Pilot(pilot),
        added: "Nov 4".into(),
        checks: checks([CheckState::Waiting; 3]),
        run: None,
        conversation: vec![],
        output: None,
        files: 0,
        board: None,
        need: None,
        last_check: None,
        thread: None,
        mergeable: false,
        links: vec![],
        asked_by: None,
        planned_by: None,
        since: None,
    }
}

/// A goal typed into the board's prompt box: a queued ticket nobody has picked up yet, the person's words as its title.
pub fn goal(id: i64, title: &str) -> Ticket {
    let mut t = ticket(id, "", Mark::Lead, "", Status::Queued);
    t.title = title.into();
    t.prompt = title.into();
    t.worker = Worker::Model("Unassigned".into());
    t.added_by = Who::me();
    t.spec_by = Who::me();
    t.added = "Now".into();
    t
}

/// 505's run of the signup form.
pub fn signup_run() -> Run {
    Run {
        took: "4m 12s".into(),
        steps: vec![
            Step { text: "Read the homepage and waitlist code".into(), meta: Some("3 files".into()), done: true },
            Step { text: "Edited SignupForm.tsx".into(), meta: Some("+84 -12".into()), done: true },
            Step { text: "Edited api/waitlist.ts".into(), meta: Some("+31 -4".into()), done: true },
            Step { text: "Ran tests".into(), meta: Some("42 passed".into()), done: true },
            Step { text: "Running lint".into(), meta: None, done: false },
        ],
        rounds: 2,
        cost: Some(1.4),
    }
}

/// 504's conversation.
pub fn signup_conversation() -> Vec<Msg> {
    vec![
        Msg { who: Who::me(), at: clock(14, 14), text: "Keep the Join button disabled until the email looks valid.".into() },
        Msg { who: Who::Pilot(Mark::Lead), at: clock(14, 15), text: "Done. Join waits for a valid email. Re-running checks.".into() },
    ]
}

/// 506's lint output.
pub fn lint_output() -> Output {
    Output {
        check: "Lint clean".into(),
        lines: ["src/home/SignupForm.tsx", "  41:7  error  'oldEmail' is assigned but never used", "", "1 problem"].map(SharedString::from).to_vec(),
    }
}

/// What Factory reads: the fixtures or nothing (the person's store is read by `real.rs`).
pub trait FactorySource {
    fn tickets(&self) -> Vec<Ticket>;
}

pub struct Fixtures;

/// Nothing connected yet: no tickets.
pub struct Empty;

impl FactorySource for Empty {
    fn tickets(&self) -> Vec<Ticket> {
        Vec::new()
    }
}

pub fn sample() -> &'static dyn FactorySource {
    if empty_workspace() {
        &Empty
    } else {
        &Fixtures
    }
}

impl FactorySource for Fixtures {
    fn tickets(&self) -> Vec<Ticket> {
        use CheckState::*;
        let mut v = vec![
            ticket(101, "Cookie banner", Mark::Shipper, "GPT-6 Luna", Status::Queued),
            Ticket {
                prompt: "Add a signup form to the homepage so visitors can join the waitlist without leaving the page.".into(),
                spec: "The homepage hero gets an email field and a Join button. Entries save to the waitlist and get a confirmation email. A repeat email shows a short note instead of an error.".into(),
                spec_by: Who::Pilot(Mark::Lead),
                added_by: Who::me(),
                asked_by: Some(Who::me().name()),
                planned_by: Some(Who::Pilot(Mark::Lead).name()),
                checks: checks([Passed, Running, Waiting]),
                run: Some(signup_run()),
                files: 3,
                ..ticket(SIGNUP_FORM, "Signup form", Mark::Lead, "Composer 2", Status::Building)
            },
            Ticket {
                prompt: "Count visits to the launch page and show them on the dashboard.".into(),
                spec: "The launch page records one visit per session. The dashboard shows visits per day for the last 30 days.".into(),
                checks: checks([Running, Waiting, Waiting]),
                conversation: vec![
                    Msg { who: Who::me(), at: clock(13, 2), text: "Put the date range in the chart title.".into() },
                    Msg { who: Who::Pilot(Mark::Shipper), at: clock(13, 3), text: "Done. It reads Visits, Oct 6 to Nov 5.".into() },
                ],
                ..ticket(103, "Launch page visits", Mark::Shipper, "Sonnet 5.5", Status::Building)
            },
            Ticket {
                prompt: "Add a light and dark switch to the site header.".into(),
                spec: "A two-way switch in the header. The choice is saved and follows the system until it is changed.".into(),
                checks: checks([Passed, Failed, Passed]),
                output: Some(Output {
                    check: "Lint clean".into(),
                    lines: ["src/header/ThemeToggle.tsx", "  12:3  error  'stored' is assigned but never used", "", "1 problem"].map(SharedString::from).to_vec(),
                }),
                files: 2,
                ..ticket(104, "Dark mode toggle", Mark::Scout, "Grok 4", Status::Checking)
            },
            Ticket {
                prompt: "Compress the blog images so pages load faster.".into(),
                spec: "Images are resized and converted to WebP at build time. Pages keep the original as a fallback.".into(),
                checks: checks([Passed, Passed, Passed]),
                files: 4,
                ..ticket(105, "Image compression", Mark::Shipper, "GPT-6 Luna", Status::NeedsPerson)
            },
            Ticket { checks: checks([Passed; 3]), files: 1, ..ticket(106, "Footer links", Mark::Lead, "Composer 2", Status::Done) },
            Ticket { checks: checks([Passed; 3]), files: 1, ..ticket(107, "Launch banner copy", Mark::Scout, "Sonnet 5.5", Status::Done) },
        ];
        // Minutes in their column at the frozen clock: a fresh queue, a run 12 minutes in, one stuck for three hours.
        for (id, m) in [(101, 4), (102, 12), (103, 180), (104, 8), (105, 2 * 1440), (106, 60), (107, 300)] {
            if let Some(t) = v.iter_mut().find(|t| t.id == id) {
                t.since = Some(SAMPLE_NOW - m * MIN);
            }
        }
        let later = [
            (108, "App store screenshots", Who::me(), Priority::Low, "Nov 2"),
            (109, "Search on the docs site", Who::Pilot(Mark::Lead), Priority::Med, "Nov 1"),
            (110, "Status page", Who::Pilot(Mark::Shipper), Priority::Low, "Oct 30"),
            (111, "Push notifications", Who::Pilot(Mark::Scout), Priority::High, "Oct 29"),
            (112, "Offline mode", Who::me(), Priority::Med, "Oct 27"),
        ];
        for (id, title, by, priority, added) in later {
            v.push(Ticket { added_by: by, priority, added: added.into(), ..ticket(id, title, Mark::Lead, "Composer 2", Status::Later) });
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// B4: the names the owner's tickets and usage carry map to their provider's logo, not a default glyph.
    #[test]
    fn model_names_from_the_store_map_to_their_provider() {
        use nova_kit::catalog::Provider::*;
        let names = [
            ("sonnet-5.5 high", Some(Anthropic)),
            ("opus-5.5-xhigh", Some(Anthropic)),
            ("claude-fable-5-1", Some(Anthropic)),
            ("claude-haiku-4-5-20251001", Some(Anthropic)),
            ("gpt-6.1-sol", Some(OpenAI)),
            ("gpt-6-luna high", Some(OpenAI)),
            ("codex", Some(OpenAI)),
            ("Composer 2", Some(Cursor)),
            ("grok-4", Some(Xai)),
            ("gemini-2.5-pro", Some(Google)),
            ("", None),
            ("UI builder", None),
        ];
        for (name, want) in names {
            assert_eq!(provider_of(name), want, "{name}");
        }
    }

    #[test]
    fn every_status_maps_to_the_gaps_columns() {
        let got: Vec<_> = Status::ALL.iter().map(|s| (*s, Column::of(*s))).collect();
        for (s, c) in got {
            let want = match s {
                Status::Later => None,
                Status::Queued => Some(Column::Queued),
                Status::Planning | Status::Building => Some(Column::Running),
                Status::Checking | Status::Gates | Status::Review => Some(Column::Checking),
                Status::NeedsPerson | Status::Failed => Some(Column::Needs),
                Status::Done => Some(Column::Done),
            };
            assert_eq!(c, want, "{s:?}");
        }
    }

    #[test]
    fn the_fixture_board_matches_501() {
        let t = Fixtures.tickets();
        let counts: Vec<_> = columns(&t).into_iter().map(|(c, v)| (c.title(), v.len())).collect();
        // BRAND 11 renamed the columns to the factory's stations; the counts are unchanged.
        assert_eq!(counts, [("Plan", 1), ("Build", 2), ("Checks", 1), ("Review", 1), ("Shipped", 2)]);
        let ids: std::collections::HashSet<_> = t.iter().map(|x| x.id).collect();
        assert_eq!(ids.len(), t.len(), "ticket ids are unique");
        assert_eq!(later(&t).len(), 5, "502 lists five");
    }

    #[test]
    fn the_crew_is_every_pilot_and_each_model_on_the_line() {
        let t = Fixtures.tickets();
        let caps = [(Who::Pilot(Mark::Lead), false), (Who::Pilot(Mark::Scout), false), (Who::Pilot(Mark::Reviewer), false)];
        let got: Vec<(String, bool)> = crew(&t, &caps).into_iter().map(|(w, b)| (w.words(), b)).collect();
        assert_eq!(
            got,
            [
                ("Pilot Lead".to_string(), true),
                ("Pilot Scout".to_string(), true),
                ("Pilot Reviewer".to_string(), false),
                ("Model Sonnet 5.5".to_string(), true),
            ],
            "Lead builds the signup form, Scout's toggle is checking, Reviewer is idle, Sonnet runs launch visits"
        );
    }

    #[test]
    fn status_lines_read_like_the_cards() {
        let t = Fixtures.tickets();
        let by = |id: i64| t.iter().find(|x| x.id == id).unwrap();
        assert_eq!(by(101).line(), Line::Waiting);
        assert_eq!(by(SIGNUP_FORM).line(), Line::Running);
        assert_eq!(by(104).line(), Line::Checks { passed: 2, total: 3 }, "501 card: 2 of 3 checks");
        assert_eq!(by(104).status_word(), "Checks failed", "its header names the failure");
        assert_eq!(by(105).line(), Line::ApproveMerge);
        assert_eq!(by(106).line(), Line::Merged);
        assert_eq!(by(SIGNUP_FORM).status_word(), "Running");
        assert_eq!(by(105).status_word(), "Needs you");
        let mut needs = by(105).clone();
        needs.checks[2].state = CheckState::Failed;
        assert_eq!(needs.line(), Line::ChecksFailed);
    }

    #[test]
    fn nothing_connected_has_no_tickets_and_the_sample_is_neutral() {
        assert!(Empty.tickets().is_empty());
        assert!(columns(&Empty.tickets()).iter().all(|(_, v)| v.is_empty()));
        assert_eq!(Priority::Med.word(), "Medium");
        for t in Fixtures.tickets() {
            // `added_by` can be the signed-in person (the OS account's own name): neutral means the
            // invented words name nobody real, so their name is skipped, a Pilot's is still checked.
            let me = nova_kit::platform::me().name;
            let added = t.added_by.name();
            let mut words = vec![t.title.to_string(), t.prompt.to_string(), t.spec.to_string()];
            if added.as_ref() != me {
                words.push(added.to_string());
            }
            words.extend(t.conversation.iter().map(|m| m.text.to_string()));
            words.extend(t.output.iter().flat_map(|o| o.lines.iter().map(|l| l.to_string())));
            for w in &words {
                for banned in crate::pages::home::platform::BANNED {
                    assert!(!w.contains(banned), "{w} has {banned}");
                }
            }
        }
    }
}
