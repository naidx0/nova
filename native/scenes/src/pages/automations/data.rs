//! Automations view models and the fixtures they run on (SCREENS 301 to 312).
//!
//! The shapes follow core `control.rs` (`ControlItem { id, kind, name, detail, agent, enabled, data }`)
//! and `scheduler.rs` (`Trigger::Schedule { freq, time: "HH:MM" }`, `AutomationRun`), widened by the
//! fields GAPS.md 2.5 lists as missing (icon, runner, post_to, sandbox, group, the webhook, git, email
//! and manual triggers, per-run duration, cost, tokens, result line and timed steps), kept in the
//! item's `data`. Scenes read the fixtures, `SEQUENCE_EMPTY` nothing, and the running app the
//! person's control plane (`real.rs`).

use gpui::SharedString;
use nova_data::serde_json::Value;
use nova_kit::icons::Mark;

use crate::pages::home::ui::Mate;

use crate::pages::home::platform::{clock as clock_hm, empty_workspace, stamp, this_device, Day};

/// The sample workspace's channel results post to (the sidebar's first; fixtures.rs).
pub const MAIN_CHANNEL: &str = "site-launch";

/// The five trigger kinds, in the order the trigger chips draw them (303 to 307).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TriggerKind {
    Schedule,
    Webhook,
    Git,
    Email,
    Manual,
}

impl TriggerKind {
    pub const ALL: [TriggerKind; 5] = [Self::Schedule, Self::Webhook, Self::Git, Self::Email, Self::Manual];

    pub fn label(self) -> &'static str {
        match self {
            Self::Schedule => "Schedule",
            Self::Webhook => "Webhook",
            Self::Git => "Git",
            Self::Email => "Email",
            Self::Manual => "Manual",
        }
    }

    /// The path segment ("new/webhook").
    pub fn slug(self) -> &'static str {
        match self {
            Self::Schedule => "schedule",
            Self::Webhook => "webhook",
            Self::Git => "git",
            Self::Email => "email",
            Self::Manual => "manual",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.slug() == s)
    }

    /// Chip and card-header icon. `webhook` is drawn on redesign/icons and not embedded yet: the
    /// lookup falls back to `plug` until it lands (TODO icons).
    pub fn icon(self) -> &'static str {
        match self {
            Self::Schedule => "clock",
            Self::Webhook => "webhook",
            Self::Git => "git-branch",
            Self::Email => "mail",
            Self::Manual => "play",
        }
    }
}

/// How often a schedule repeats (303 segmented control). Core's `Frequency` has hourly, daily,
/// weekdays, weekly and monthly; weekdays is daily on Mo to Fr here, and custom is any day set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Hourly,
    Daily,
    Weekly,
    Custom,
}

impl Repeat {
    pub const ALL: [Repeat; 4] = [Self::Hourly, Self::Daily, Self::Weekly, Self::Custom];
    pub fn label(self) -> &'static str {
        match self {
            Self::Hourly => "Hourly",
            Self::Daily => "Daily",
            Self::Weekly => "Weekly",
            Self::Custom => "Custom",
        }
    }
}

pub const DAYS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
const DAY_NAMES: [&str; 7] = ["Mondays", "Tuesdays", "Wednesdays", "Thursdays", "Fridays", "Saturdays", "Sundays"];

/// Time zones offered by the 303 select (IANA ids behind the city names).
pub const TIME_ZONES: &[(&str, &str)] = &[
    ("Toronto", "America/Toronto"),
    ("New York", "America/New_York"),
    ("Chicago", "America/Chicago"),
    ("Denver", "America/Denver"),
    ("Los Angeles", "America/Los_Angeles"),
    ("London", "Europe/London"),
    ("Paris", "Europe/Paris"),
    ("Berlin", "Europe/Berlin"),
    ("Tokyo", "Asia/Tokyo"),
    ("Sydney", "Australia/Sydney"),
    ("UTC", "UTC"),
];

/// Every half hour, as core stores it ("09:00").
pub fn times() -> Vec<String> {
    (0..48).map(|i| format!("{:02}:{:02}", i / 2, (i % 2) * 30)).collect()
}

/// "09:00" as the system's clock writes it ("09:00" or "9:00 AM").
pub fn clock(hhmm: &str) -> String {
    let (h, m) = hhmm.split_once(':').and_then(|(h, m)| Some((h.parse().ok()?, m.parse().ok()?))).unwrap_or((0, 0));
    clock_hm(h, m)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Schedule {
    pub repeat: Repeat,
    /// "HH:MM", local to `tz` (core `scheduler::parse_hm`).
    pub time: String,
    pub days: [bool; 7],
    /// City name from [`TIME_ZONES`].
    pub tz: String,
}

impl Schedule {
    pub fn daily(time: &str, weekdays_only: bool) -> Self {
        let mut days = [true; 7];
        if weekdays_only {
            days[5] = false;
            days[6] = false;
        }
        Self { repeat: Repeat::Daily, time: time.into(), days, tz: "Toronto".into() }
    }

    pub fn weekly(day: usize, time: &str) -> Self {
        let mut days = [false; 7];
        days[day] = true;
        Self { repeat: Repeat::Weekly, time: time.into(), days, tz: "Toronto".into() }
    }

    /// The list subline and the detail meta ("Weekdays 8:00", "Mondays 9:00", "Daily 1:00").
    pub fn summary(&self) -> String {
        let t = clock(&self.time);
        if self.repeat == Repeat::Hourly {
            return format!("Hourly at :{}", self.time.get(3..5).unwrap_or("00"));
        }
        let on: Vec<usize> = (0..7).filter(|&i| self.days[i]).collect();
        let when = match on.as_slice() {
            [] => "Never".to_string(),
            [d] => DAY_NAMES[*d].to_string(),
            all if all.len() == 7 => "Daily".to_string(),
            [0, 1, 2, 3, 4] => "Weekdays".to_string(),
            [5, 6] => "Weekends".to_string(),
            days => days.iter().map(|&d| DAYS[d]).collect::<Vec<_>>().join(" "),
        };
        format!("{when} {t}")
    }

    /// [`Self::summary`] with the zone's city when it is not `home` ("Daily 9:00 AM New York" on a Toronto computer).
    pub fn summary_in(&self, home: &str) -> String {
        match self.repeat != Repeat::Hourly && self.tz != home {
            true => format!("{} {}", self.summary(), self.tz),
            false => self.summary(),
        }
    }
}

pub const GIT_EVENTS: [&str; 4] = ["PR opened", "Push to main", "Tag", "Check failed"];
/// Where a manual automation can be started from (307 "Start from").
pub const RUN_FROM: [&str; 3] = ["Sidebar", "Command menu", "Phone"];
pub const REPLY_AS: [&str; 3] = ["Draft for me", "Send", "Do not reply"];
pub const FROM_OPTIONS: [&str; 3] = ["Anyone", "My team", "Known senders"];
pub const REPOS: [&str; 3] = ["harbor/website", "harbor/mobile-app", "harbor/docs"];

/// The sandboxes a run can use: this device ("This PC" or "This Mac"), the Mac mini, and the cloud once the core
/// offers it.
pub fn sandboxes() -> Vec<&'static str> {
    let mut v = vec![this_device(), "Mac mini"];
    if crate::chat::view::cloud_offered() {
        v.push("Cloud");
    }
    v
}

#[derive(Clone, Debug, PartialEq)]
pub struct Webhook {
    /// The path the list shows ("/hooks/uptime").
    pub path: String,
    pub url: String,
    pub secret: String,
    /// `type == "monitor.down"`; empty means every event.
    pub filter: String,
    pub last_event: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Git {
    pub repo: String,
    pub events: [bool; 4],
    /// "main, release/*"
    pub branches: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Email {
    pub address: String,
    pub from: String,
    pub subject_has: String,
    pub reply_as: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Manual {
    pub from: [bool; 3],
    pub ask_input: bool,
    pub input_label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Trigger {
    Schedule(Schedule),
    Webhook(Webhook),
    Git(Git),
    Email(Email),
    Manual(Manual),
}

impl Trigger {
    pub fn kind(&self) -> TriggerKind {
        match self {
            Self::Schedule(_) => TriggerKind::Schedule,
            Self::Webhook(_) => TriggerKind::Webhook,
            Self::Git(_) => TriggerKind::Git,
            Self::Email(_) => TriggerKind::Email,
            Self::Manual(_) => TriggerKind::Manual,
        }
    }

    /// [`Self::summary`], a schedule naming its zone when that is not `home`.
    pub fn summary_in(&self, home: &str) -> String {
        match self {
            Self::Schedule(s) => s.summary_in(home),
            _ => self.summary(),
        }
    }

    /// The line under the name (301) and the When column (312).
    pub fn summary(&self) -> String {
        match self {
            Self::Schedule(s) => s.summary(),
            Self::Webhook(w) => format!("POST {}", w.path),
            Self::Git(g) => {
                let repo = g.repo.rsplit(['/', '\\']).next().unwrap_or(&g.repo);
                match (g.events[0], g.events[1]) {
                    (true, _) => format!("PR opened in {repo}"),
                    (false, true) => "Merge to main".to_string(),
                    _ if g.events[2] => format!("Tag in {repo}"),
                    _ => format!("Check failed in {repo}"),
                }
            }
            Self::Email(e) => format!("Email to {}", e.address),
            Self::Manual(m) => {
                let places: Vec<&str> = (0..3).filter(|&i| m.from[i]).map(|i| RUN_FROM[i]).collect();
                if places.is_empty() {
                    "Manual".into()
                } else {
                    format!("From {}", places.join(", "))
                }
            }
        }
    }
}

/// Who runs an automation: a pilot, or an installed agent directly ("Claude Code"; its model is the agent's own).
#[derive(Clone, Debug, PartialEq)]
pub enum Runner {
    Pilot(Mark),
    /// One of the person's own pilots.
    Mate(Mate),
    Model(Model),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Gpt51Codex,
    Composer2,
    Sonnet45,
}

impl Model {
    pub const ALL: [Model; 3] = [Self::Gpt51Codex, Self::Composer2, Self::Sonnet45];
    pub fn name(self) -> &'static str {
        match self {
            Self::Gpt51Codex => "GPT-6 Luna",
            Self::Composer2 => "Composer 2",
            Self::Sonnet45 => "Sonnet 5.5",
        }
    }
    /// The agent that runs this model: what a runner list shows (the model is the agent's own).
    pub fn agent_name(self) -> &'static str {
        match self {
            Self::Gpt51Codex => "Codex",
            Self::Composer2 => "Cursor",
            Self::Sonnet45 => "Claude Code",
        }
    }
    /// The provider's mark (the kit catalog's one model list).
    pub fn icon(self) -> Option<&'static str> {
        nova_kit::catalog::model_icon(self.name())
    }
}

pub const PILOTS: [Mark; 4] = [Mark::Lead, Mark::Scout, Mark::Shipper, Mark::Reviewer];

impl Runner {
    pub fn name(&self) -> SharedString {
        match self {
            Self::Pilot(m) => m.name().into(),
            Self::Mate(m) => m.name.clone(),
            Self::Model(m) => m.agent_name().into(),
        }
    }
    /// Every runner the Pilot select offers: the pilots, then agents directly.
    pub fn all() -> Vec<Runner> {
        PILOTS.iter().map(|&m| Runner::Pilot(m)).chain(Model::ALL.iter().map(|&m| Runner::Model(m))).collect()
    }
}

/// List groups (301): Briefs is a group of schedules, the rest follow the trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Briefs,
    Schedule,
    Webhook,
    Git,
    Email,
    Manual,
}

impl Group {
    pub const ALL: [Group; 6] = [Self::Briefs, Self::Schedule, Self::Webhook, Self::Git, Self::Email, Self::Manual];
    pub fn label(self) -> &'static str {
        match self {
            Self::Briefs => "Briefs",
            Self::Schedule => "Schedule",
            Self::Webhook => "Webhook",
            Self::Git => "Git",
            Self::Email => "Email",
            Self::Manual => "Manual",
        }
    }
    pub fn of(kind: TriggerKind) -> Self {
        match kind {
            TriggerKind::Schedule => Self::Schedule,
            TriggerKind::Webhook => Self::Webhook,
            TriggerKind::Git => Self::Git,
            TriggerKind::Email => Self::Email,
            TriggerKind::Manual => Self::Manual,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunStatus {
    Passed,
    Failed,
    Running,
}

/// One step of a run log (309): icon, text, time, and whether it is a warning.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub icon: &'static str,
    pub text: String,
    pub at: String,
    pub warn: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// "Today 9:01", "Nov 2, 9:00".
    pub when: String,
    /// Breadcrumb form, the same words ("Yesterday 9:00").
    pub title: String,
    pub status: RunStatus,
    pub result: String,
    pub duration: String,
    pub cost: String,
    pub tokens: u32,
    pub model: Model,
    pub steps: Vec<Step>,
    /// The pilot's one-line result (309 result card).
    pub summary: String,
    /// The person's store: the thread the run worked in.
    pub thread: Option<i64>,
    /// When it started, in ms (0 in samples): the Routines table sorts its Last column by it (R10i).
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Automation {
    pub id: String,
    pub name: String,
    pub icon: &'static str,
    pub group: Group,
    pub trigger: Trigger,
    pub runner: Runner,
    /// The model a git automation reviews with (305 "Model").
    pub agent: Model,
    pub prompt: String,
    pub sandbox: String,
    /// Channel name without the hash.
    pub post_to: String,
    pub enabled: bool,
    /// The list's last-run text ("Ran 7:58", "3 today").
    pub last: String,
    pub runs_total: u32,
    pub runs: Vec<Run>,
    /// The person's store: the project folder it belongs to and its stored `data` (kept on an edit).
    pub project: String,
    pub stored: Value,
}

/// A template card (310).
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    pub icon: &'static str,
    pub title: &'static str,
    pub blurb: &'static str,
    pub category: &'static str,
    pub trigger: Trigger,
    pub runner: Runner,
    pub prompt: &'static str,
}

pub const TEMPLATE_FILTERS: [&str; 6] = ["All", "Briefs", "Coding", "Inbox", "Monitoring", "Team"];

/// Where the automations come from.
pub trait Source {
    fn automations(&self) -> Vec<Automation>;
    fn templates(&self) -> Vec<Template>;
    fn channels(&self) -> Vec<SharedString>;
}

/// The fixtures, copied from the reference screens.
pub struct Fixtures;

/// Nothing connected yet: no automations; the templates and channels still offer a start.
pub struct Empty;

impl Source for Empty {
    fn automations(&self) -> Vec<Automation> {
        Vec::new()
    }
    fn templates(&self) -> Vec<Template> {
        Fixtures.templates()
    }
    fn channels(&self) -> Vec<SharedString> {
        Fixtures.channels()
    }
}

/// The one switch to real data: return the seq-shell backed source here once it lands on main.
pub fn source() -> Box<dyn Source> {
    if empty_workspace() {
        Box::new(Empty)
    } else {
        Box::new(Fixtures)
    }
}

fn step(icon: &'static str, text: &str, at: &str) -> Step {
    Step { icon, text: text.into(), at: at.into(), warn: false }
}

fn site_runs() -> Vec<Run> {
    let run = |when: &str, title: &str, status, result: &str, duration: &str, cost: &str, tokens| Run {
        when: when.into(),
        title: title.into(),
        status,
        result: result.into(),
        duration: duration.into(),
        cost: cost.into(),
        tokens,
        model: Model::Sonnet45,
        steps: Vec::new(),
        summary: String::new(),
        thread: None,
        at: 0,
    };
    let on = |day: &'static str, m: u32| stamp(Day::On(day), 9, m);
    let mut yesterday = run(&stamp(Day::Yesterday, 9, 0), &stamp(Day::Yesterday, 9, 0), RunStatus::Passed, "/blog slowed to 3.4 s", "1m 10s", "$0.12", 9840);
    yesterday.steps = vec![
        step("clock", "Started by schedule", "9:00:00"),
        step("globe", "Opened example.com", "9:00:04"),
        step("eye", "Checked 24 links", "9:00:09"),
        step("globe", "Opened /features", "9:00:15"),
        step("globe", "Opened /blog", "9:00:22"),
        step("globe", "Opened /signup", "9:00:30"),
        step("brain-lobes", "Compared with yesterday", "9:00:51"),
        Step { icon: "alert-circle", text: "/blog loads in 3.4 s, up from 1.2 s".into(), at: "9:00:58".into(), warn: true },
        step("message-square", "Posted to #site-launch", "9:01:10"),
        step("check", "Done", "1m 10s"),
    ];
    yesterday.summary = "The blog page slowed from 1.2 s to 3.4 s. The other pages are fine.".into();
    let quiet = |when: &str, d: &str, c: &str, tokens| {
        let mut r = run(when, when, RunStatus::Passed, "All pages fine", d, c, tokens);
        r.steps = vec![
            step("clock", "Started by schedule", "9:00:00"),
            step("globe", "Opened 4 pages", "9:00:12"),
            step("brain-lobes", "Compared with yesterday", "9:00:31"),
            step("check", "Done", d),
        ];
        r.summary = "Every page loads and every link works.".into();
        r
    };
    let mut failed = run(&on("Nov 2,", 0), &on("Nov 2,", 0), RunStatus::Failed, "example.com did not answer in time", "3m", "$0.05", 4120);
    failed.steps = vec![
        step("clock", "Started by schedule", "9:00:00"),
        Step { icon: "alert-circle", text: "example.com did not answer in time".into(), at: "9:03:00".into(), warn: true },
    ];
    failed.summary = "example.com did not answer in 3 minutes.".into();
    vec![
        quiet(&stamp(Day::Today, 9, 1), "42s", "$0.08", 6900),
        yesterday,
        failed,
        quiet(&on("Nov 1,", 0), "38s", "$0.07", 6400),
        quiet(&on("Oct 31,", 1), "40s", "$0.07", 6500),
    ]
}

#[allow(clippy::too_many_arguments)]
fn auto(id: &str, name: &str, icon: &'static str, group: Group, trigger: Trigger, runner: Runner, enabled: bool, last: &str) -> Automation {
    Automation {
        id: id.into(),
        name: name.into(),
        icon,
        group,
        trigger,
        runner,
        agent: Model::Sonnet45,
        prompt: String::new(),
        sandbox: this_device().into(),
        post_to: MAIN_CHANNEL.into(),
        enabled,
        last: last.into(),
        runs_total: 0,
        runs: Vec::new(),
        project: String::new(),
        stored: Value::Null,
    }
}

pub fn webhook(path: &str, id: &str, filter: &str) -> Webhook {
    Webhook {
        path: path.into(),
        url: format!("https://hooks.example.com/harbor/{id}"),
        secret: "whsec_9f2c41d07e8b3kq".into(),
        filter: filter.into(),
        last_event: Some("200, 2m ago".into()),
    }
}

impl Source for Fixtures {
    fn automations(&self) -> Vec<Automation> {
        let mut site = auto(
            "site-check",
            "Site check",
            "eye",
            Group::Schedule,
            Trigger::Schedule(Schedule::daily("09:00", false)),
            Runner::Pilot(Mark::Scout),
            true,
            &format!("Ran {}", clock_hm(9, 1)),
        );
        site.prompt = "Open every page of the site, check the links and load times, and post to #site-launch only if a page breaks or takes more than 2 seconds.".into();
        site.runs_total = 31;
        site.runs = site_runs();
        let mut v = vec![
            auto(
                "morning-brief",
                "Morning brief",
                "sun",
                Group::Briefs,
                Trigger::Schedule(Schedule::daily("08:00", true)),
                Runner::Pilot(Mark::Lead),
                true,
                &format!("Ran {}", clock_hm(7, 58)),
            ),
            auto(
                "weekly-traffic-digest",
                "Weekly traffic digest",
                "bar-chart",
                Group::Briefs,
                Trigger::Schedule(Schedule::weekly(0, "09:00")),
                Runner::Pilot(Mark::Shipper),
                false,
                "Paused",
            ),
            auto(
                "nightly-factory-run",
                "Nightly factory run",
                "moon",
                Group::Schedule,
                Trigger::Schedule(Schedule::daily("01:00", false)),
                Runner::Model(Model::Gpt51Codex),
                true,
                &format!("Ran {}", clock_hm(1, 4)),
            ),
            site,
            auto(
                "uptime-alert",
                "Uptime alert",
                "bell",
                Group::Webhook,
                Trigger::Webhook(webhook("/hooks/uptime", "7f2a", "type == \"monitor.down\"")),
                Runner::Pilot(Mark::Scout),
                true,
                "3 today",
            ),
            auto(
                "vercel-deploy-failed",
                "Vercel deploy failed",
                "arrow-up",
                Group::Webhook,
                Trigger::Webhook(webhook("/hooks/vercel", "c91e", "type == \"deployment.error\"")),
                Runner::Model(Model::Composer2),
                true,
                "Oct 30",
            ),
            auto(
                "review-every-pull-request",
                "Review every pull request",
                "git-pull-request",
                Group::Git,
                Trigger::Git(Git { repo: "harbor/website".into(), events: [true, false, false, false], branches: "main, release/*".into() }),
                Runner::Model(Model::Sonnet45),
                true,
                "12 this week",
            ),
            auto(
                "test-on-merge-to-main",
                "Test on merge to main",
                "check",
                Group::Git,
                Trigger::Git(Git { repo: "harbor/website".into(), events: [false, true, false, false], branches: "main".into() }),
                Runner::Model(Model::Gpt51Codex),
                true,
                &format!("Passed {}", clock_hm(10, 12)),
            ),
            auto(
                "support-inbox-triage",
                "Support inbox triage",
                "inbox",
                Group::Email,
                Trigger::Email(Email {
                    address: "support@example.com".into(),
                    from: "Anyone".into(),
                    subject_has: String::new(),
                    reply_as: "Draft for me".into(),
                }),
                Runner::Pilot(Mark::Scout),
                true,
                "41 this week",
            ),
        ];
        for a in v.iter_mut().filter(|a| a.prompt.is_empty()) {
            a.prompt = format!("{}.", a.name);
        }
        v
    }

    fn templates(&self) -> Vec<Template> {
        let t = |icon, title, blurb, category, trigger, runner, prompt| Template { icon, title, blurb, category, trigger, runner, prompt };
        vec![
            t("sun", "Morning brief", "Calendar, inbox and news at 8:00", "Briefs", Trigger::Schedule(Schedule::daily("08:00", true)), Runner::Pilot(Mark::Lead), "Brief me on my calendar, inbox and the news that matters to the team."),
            t("eye", "Watch a page", "Tell me when a page changes", "Monitoring", Trigger::Schedule(Schedule::daily("09:00", false)), Runner::Pilot(Mark::Scout), "Check the page and tell me what changed since the last run."),
            t("git-pull-request", "Review pull requests", "Every PR gets a review", "Coding", Trigger::Git(Git { repo: "harbor/website".into(), events: [true, false, false, false], branches: "main".into() }), Runner::Model(Model::Sonnet45), "Review the pull request and leave comments on anything risky."),
            t("inbox", "Triage an inbox", "Label, draft, archive", "Inbox", Trigger::Email(Email { address: "support@example.com".into(), from: "Anyone".into(), subject_has: String::new(), reply_as: "Draft for me".into() }), Runner::Pilot(Mark::Scout), "Label each email, draft a reply and archive what needs nothing."),
            t("bar-chart", "Weekly digest", "Monday summary of metrics", "Briefs", Trigger::Schedule(Schedule::weekly(0, "09:00")), Runner::Pilot(Mark::Shipper), "Summarise last week's metrics and what moved."),
            t("bell", "Site down", "Uptime webhook to the team", "Team", Trigger::Webhook(webhook("/hooks/uptime", "7f2a", "type == \"monitor.down\"")), Runner::Pilot(Mark::Scout), "Tell the team which page is down and since when."),
            t("arrow-up", "Deploy failed", "Fix forward or roll back", "Coding", Trigger::Webhook(webhook("/hooks/vercel", "c91e", "type == \"deployment.error\"")), Runner::Model(Model::Composer2), "Find why the deploy failed, then fix forward or roll back."),
            t("notepad", "Release notes", "From merged PRs every Friday", "Team", Trigger::Schedule(Schedule::weekly(4, "16:00")), Runner::Pilot(Mark::Lead), "Write release notes from this week's merged pull requests."),
            t("globe", "Track a competitor", "Launches, posts and hiring", "Monitoring", Trigger::Schedule(Schedule::daily("09:00", false)), Runner::Pilot(Mark::Scout), "Track the competitor's launches, posts and hiring and report changes."),
        ]
    }

    fn channels(&self) -> Vec<SharedString> {
        [MAIN_CHANNEL, "launch-film", "factory-rules", "release-notes"].map(SharedString::from).to_vec()
    }
}

/// The 311 icon picker: 40 icons in the drawn order (8 x 5). The second name is the stand-in drawn
/// while the first is still on redesign/icons and not embedded (TODO icons: drop the stand-ins when
/// `kit/src/assets.rs` embeds the lane's picker set).
pub const PICKER_ICONS: [(&str, &str); 40] = [
    ("sun", "sun"),
    ("moon", "moon"),
    ("eye", "search"),
    ("bar-chart", "layout"),
    ("credit-card", "credit-card"),
    ("arrow-up", "arrow-up"),
    ("git-pull-request", "git-branch"),
    ("check", "check"),
    ("inbox", "inbox"),
    ("mail", "mail"),
    ("bell", "bell"),
    ("globe", "globe"),
    ("notepad", "file-text"),
    ("code", "code"),
    ("terminal", "terminal"),
    ("git-branch", "git-branch"),
    ("webhook", "plug"),
    ("clock", "clock"),
    ("calendar", "clock"),
    ("zap", "spark"),
    ("brain-lobes", "brain"),
    ("spark", "spark"),
    ("automations", "automations"),
    ("table", "table"),
    ("file-text", "file-text"),
    ("monitor", "monitor"),
    ("image", "layout"),
    ("film", "layers"),
    ("audio-lines", "mic"),
    ("users", "at-sign"),
    ("home", "home"),
    ("shield", "shield-check"),
    ("key", "key"),
    ("lock", "lock"),
    ("gauge", "sliders"),
    ("sandbox", "sandbox"),
    ("wrench", "wrench"),
    ("lightbulb", "spark"),
    ("layers", "layers"),
    ("search", "search"),
];

/// The icon to draw for `name`: itself when embedded, else its picker stand-in, else `automations`.
pub fn glyph(name: &str) -> &str {
    if nova_kit::icons::path(name).is_some() {
        return name;
    }
    PICKER_ICONS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, s)| *s)
        .or(match name {
            "webhook" => Some("plug"),
            "copy" => Some("layers"),
            // Back-compat: an automation saved with the old box glyph's name still draws it, now as `sandbox`.
            "cube" => Some("sandbox"),
            _ => None,
        })
        .unwrap_or("automations")
}

/// Icons whose name contains `query` (case-insensitive); all of them when it is blank.
pub fn search_icons(query: &str) -> Vec<&'static str> {
    let q = query.trim().to_lowercase();
    PICKER_ICONS.iter().map(|(n, _)| *n).filter(|n| q.is_empty() || n.contains(&q) || n.replace('-', " ").contains(&q)).collect()
}

// ---------------------------------------------------------------------------------------------
// Draft from a sentence (302)

#[derive(Clone, Debug, PartialEq)]
pub enum Speaker {
    Me,
    Pilot(Mark),
    /// The app's own drafting (the person's store has no sample pilot to speak for it).
    App,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub who: Speaker,
    pub time: String,
    pub text: String,
}

/// The draft card the conversation refines (302).
#[derive(Clone, Debug, PartialEq)]
pub struct DraftCard {
    pub name: String,
    pub icon: &'static str,
    pub trigger: Trigger,
    pub runner: Runner,
    pub prompt: String,
    pub sandbox: String,
    pub post_to: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub messages: Vec<Message>,
    pub card: DraftCard,
}

/// The reference conversation (302).
pub fn sample_draft() -> Draft {
    let me = |m: u32, text: &str| Message { who: Speaker::Me, time: clock_hm(9, m), text: text.into() };
    let researcher = |m: u32, text: &str| Message { who: Speaker::Pilot(Mark::Lead), time: clock_hm(9, m), text: text.into() };
    Draft {
        messages: vec![
            me(12, "Check the site every morning and tell the channel if a page breaks."),
            researcher(12, "Here is a draft. Scout runs it."),
            me(14, "Check the signup page too, and only post if a page takes more than 2 seconds."),
            researcher(14, "Updated. Signup added, threshold set to 2 seconds."),
        ],
        card: DraftCard {
            name: "Site check".into(),
            icon: "eye",
            trigger: Trigger::Schedule(Schedule::daily("09:00", false)),
            runner: Runner::Pilot(Mark::Scout),
            prompt: "Check every page and link on the site. Post problems to #site-launch.".into(),
            sandbox: this_device().into(),
            post_to: MAIN_CHANNEL.into(),
        },
    }
}

fn has(s: &str, words: &[&str]) -> bool {
    words.iter().any(|w| s.contains(w))
}

/// An hour named in the sentence ("at 8", "8am", "7:30", "6 pm"), as "HH:MM".
fn hour_in(s: &str) -> Option<String> {
    let words: Vec<&str> = s.split(|c: char| c.is_whitespace() || c == ',' || c == '.').filter(|w| !w.is_empty()).collect();
    for (i, w) in words.iter().enumerate() {
        let (num, suffix) = w.split_at(w.find(|c: char| !c.is_ascii_digit() && c != ':').unwrap_or(w.len()));
        if num.is_empty() || !num.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            continue;
        }
        let next = words.get(i + 1).copied().unwrap_or("");
        let pm = suffix == "pm" || next == "pm";
        let am = suffix == "am" || next == "am";
        let prev = if i > 0 { words[i - 1] } else { "" };
        if !(pm || am || num.contains(':') || prev == "at") {
            continue;
        }
        let (h, m) = num.split_once(':').unwrap_or((num, "00"));
        let (Ok(mut h), Ok(m)) = (h.parse::<u32>(), m.parse::<u32>()) else { continue };
        if pm && h < 12 {
            h += 12;
        }
        if am && h == 12 {
            h = 0;
        }
        if h < 24 && m < 60 {
            return Some(format!("{h:02}:{m:02}"));
        }
    }
    None
}

/// Reads a sentence into a draft. Local rules until `automation_draft { text }` lands in core
/// (GAPS 2.5): the trigger from its words, the time and days, who runs it, and a short name.
pub fn draft_card_from(sentence: &str) -> DraftCard {
    let s = sentence.to_lowercase();
    let time = hour_in(&s);
    let trigger = if has(&s, &["pull request", " pr ", " prs", "push to", "merge"]) {
        let pr = has(&s, &["pull request", " pr ", " prs"]);
        Trigger::Git(Git { repo: "harbor/website".into(), events: [pr, !pr, false, false], branches: "main".into() })
    } else if has(&s, &["email", "inbox", "mail "]) {
        Trigger::Email(Email { address: "support@example.com".into(), from: "Anyone".into(), subject_has: String::new(), reply_as: "Draft for me".into() })
    } else if has(&s, &["webhook", "uptime", "site down", "deploy fail", "vercel"]) {
        Trigger::Webhook(webhook("/hooks/new", "a1b2", ""))
    } else if has(&s, &["when i ask", "on demand", "manually"]) {
        Trigger::Manual(Manual { from: [true, true, false], ask_input: false, input_label: String::new() })
    } else {
        let at = |default: &str| time.clone().unwrap_or_else(|| default.to_string());
        let mut sched = if has(&s, &["every hour", "hourly"]) {
            Schedule { repeat: Repeat::Hourly, ..Schedule::daily("09:00", false) }
        } else if has(&s, &["night", "nightly"]) {
            Schedule::daily(&at("01:00"), false)
        } else if has(&s, &["weekday", "workday"]) {
            Schedule::daily(&at("09:00"), true)
        } else if let Some(d) = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"].iter().position(|d| s.contains(d)) {
            Schedule::weekly(d, &at("09:00"))
        } else if has(&s, &["weekly", "every week"]) {
            Schedule::weekly(0, &at("09:00"))
        } else if has(&s, &["evening"]) {
            Schedule::daily(&at("18:00"), false)
        } else {
            Schedule::daily(&at("09:00"), false)
        };
        if let Some(t) = &time {
            sched.time = t.clone();
        }
        Trigger::Schedule(sched)
    };
    let runner = if has(&s, &["review", "test", "code", "fix", "deploy"]) {
        Runner::Model(Model::Sonnet45)
    } else if has(&s, &["metric", "churn", "revenue", "numbers", "digest"]) {
        Runner::Pilot(Mark::Shipper)
    } else if has(&s, &["brief", "research", "summar", "news", "notes"]) {
        Runner::Pilot(Mark::Lead)
    } else {
        Runner::Pilot(Mark::Scout)
    };
    let icon = match trigger.kind() {
        TriggerKind::Schedule if has(&s, &["watch", "check", "track", "monitor"]) => "eye",
        TriggerKind::Schedule if has(&s, &["night"]) => "moon",
        TriggerKind::Schedule if has(&s, &["morning", "brief"]) => "sun",
        TriggerKind::Schedule => "clock",
        TriggerKind::Webhook => "webhook",
        TriggerKind::Git => "git-pull-request",
        TriggerKind::Email => "inbox",
        TriggerKind::Manual => "play",
    };
    let mut trigger = trigger;
    // "New York time": the zone; "on this PC", "in the cloud": where; "post results to #site-launch": the channel.
    if let (Trigger::Schedule(sc), Some((city, _))) = (&mut trigger, TIME_ZONES.iter().find(|(c, _)| s.contains(&c.to_lowercase()))) {
        sc.tz = city.to_string();
    }
    let sandbox = if has(&s, &["mac mini"]) {
        "Mac mini".to_string()
    } else if has(&s, &["in the cloud", "on the cloud", "cloud sandbox"]) {
        "Cloud".to_string()
    } else {
        this_device().to_string()
    };
    let channel = s.split('#').nth(1).map(|rest| rest.chars().take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_')).collect::<String>());
    let post_to = channel.filter(|c| !c.is_empty()).unwrap_or_else(|| MAIN_CHANNEL.into());
    DraftCard { name: name_from(sentence), icon, trigger, runner, prompt: sentence.trim().to_string(), sandbox, post_to }
}

/// A short name: the first clause without timing phrases and filler, at most four words.
/// T40: a direct answer about one automation, from its own fields (the verdict line and the detail under it).
pub fn answer_about(a: &Automation, question: &str, home_tz: &str) -> (String, String) {
    let q = question.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|k| q.contains(k));
    let when = a.trigger.summary_in(home_tz);
    let who = a.runner.name();
    if has(&["when", "often", "schedule", "trigger", "start"]) {
        (format!("It runs {}.", when.to_lowercase()), format!("The trigger is {}; {who} runs it.", a.trigger.kind().label().to_lowercase()))
    } else if has(&["where", "sandbox", "computer", "device"]) {
        (format!("It runs in {}.", a.sandbox), format!("{who} runs it there, and it posts to #{}.", a.post_to))
    } else if has(&["post", "channel", "result", "tell"]) {
        (format!("It posts to #{}.", a.post_to), format!("After each run, {who} posts the result there."))
    } else if has(&["who", "pilot", "agent", "model"]) {
        (format!("{who} runs it."), format!("It runs in {} and posts to #{}.", a.sandbox, a.post_to))
    } else if has(&["last", "fail", "error", "wrong", "ran"]) {
        (if a.last.is_empty() { "It has not run yet.".to_string() } else { format!("Last run: {}.", a.last) }, format!("{} runs so far.", a.runs_total))
    } else {
        (format!("{} runs {}.", a.name, when.to_lowercase()), format!("{who} does: {} It posts to #{}.", a.prompt, a.post_to))
    }
}

pub fn name_from(sentence: &str) -> String {
    const TIMING: &[&str] = &["daily", "weekly", "hourly", "nightly", "morning", "evening", "tonight", "today", "weekdays"];
    const FILLER: &[&str] = &["please", "me", "a", "an", "the", "my", "can", "you"];
    const TRAILING: &[&str] = &["in", "on", "at", "to", "for", "of", "with", "from"];
    let lower = sentence.to_lowercase();
    let mut end = sentence.find(['.', ',', ';', '?', '!']).unwrap_or(sentence.len());
    for cut in [" and ", " then ", " if ", " when ", " so "] {
        if let Some(i) = lower.find(cut) {
            end = end.min(i);
        }
    }
    let words: Vec<&str> = sentence[..end].split_whitespace().collect();
    let mut kept = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = words[i].to_lowercase();
        let next = words.get(i + 1).map(|n| n.to_lowercase()).unwrap_or_default();
        let next_is_time = next.chars().next().is_some_and(|c| c.is_ascii_digit())
            || TIMING.contains(&next.as_str())
            || ["day", "week", "hour", "night", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "mondays", "fridays"]
                .contains(&next.as_str());
        if (w == "every" || w == "each" || w == "at" || w == "on") && next_is_time {
            i += 2;
            continue;
        }
        if TIMING.contains(&w.as_str()) || FILLER.contains(&w.as_str()) || w.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            i += 1;
            continue;
        }
        kept.push(words[i]);
        i += 1;
    }
    kept.truncate(4);
    while kept.last().is_some_and(|w| TRAILING.contains(&w.to_lowercase().as_str())) {
        kept.pop();
    }
    let mut name = kept.join(" ");
    if let Some(first) = name.get(..1) {
        name = first.to_uppercase() + &name[1..];
    }
    if name.is_empty() {
        "New routine".into()
    } else {
        name
    }
}

// ---------------------------------------------------------------------------------------------
// Validation (303 to 307): short single lines, shown next to the field after a first Create.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Name,
    Days,
    Filter,
    Events,
    Branches,
    Address,
    RunFrom,
    InputLabel,
    Prompt,
}

/// What the form holds when Create is pressed.
pub struct FormValues<'a> {
    pub name: &'a str,
    pub kind: TriggerKind,
    pub schedule: &'a Schedule,
    pub filter: &'a str,
    pub events: [bool; 4],
    pub branches: &'a str,
    pub address: &'a str,
    pub run_from: [bool; 3],
    pub ask_input: bool,
    pub input_label: &'a str,
    pub prompt: &'a str,
}

pub fn validate(v: &FormValues) -> Vec<(Field, &'static str)> {
    let mut e = Vec::new();
    if v.name.trim().is_empty() {
        e.push((Field::Name, "Add a name"));
    }
    match v.kind {
        TriggerKind::Schedule => {
            if v.schedule.repeat != Repeat::Hourly && !v.schedule.days.iter().any(|d| *d) {
                e.push((Field::Days, "Pick at least one day"));
            }
        }
        TriggerKind::Webhook => {
            let f = v.filter.trim();
            if !f.is_empty() && !(f.contains("==") || f.contains("!=")) {
                e.push((Field::Filter, "Write it as type == \"value\""));
            }
        }
        TriggerKind::Git => {
            if !v.events.iter().any(|x| *x) {
                e.push((Field::Events, "Pick an event"));
            }
            let parts: Vec<&str> = v.branches.split(',').map(str::trim).collect();
            if parts.iter().all(|p| p.is_empty()) {
                e.push((Field::Branches, "Add a branch"));
            } else if parts.iter().any(|p| p.is_empty() || p.contains(char::is_whitespace)) {
                e.push((Field::Branches, "Separate branches with commas"));
            }
        }
        TriggerKind::Email => {
            let a = v.address.trim();
            let ok = a.split_once('@').is_some_and(|(user, host)| !user.is_empty() && host.contains('.') && !host.starts_with('.') && !host.ends_with('.') && !a.contains(char::is_whitespace));
            if !ok {
                e.push((Field::Address, "Enter an email address"));
            }
        }
        TriggerKind::Manual => {
            if !v.run_from.iter().any(|x| *x) {
                e.push((Field::RunFrom, "Pick where to start it"));
            }
            if v.ask_input && v.input_label.trim().is_empty() {
                e.push((Field::InputLabel, "Add a question"));
            }
        }
    }
    if v.prompt.trim().is_empty() {
        e.push((Field::Prompt, "Add a prompt"));
    }
    e
}

/// A url-safe id from a name, unique among `taken`.
pub fn slug(name: &str, taken: &[String]) -> String {
    let mut base: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if base.is_empty() {
        base = "automation".into();
    }
    let mut id = base.clone();
    let mut n = 2;
    while taken.iter().any(|t| *t == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

/// A pseudo-random lowercase alphanumeric string (webhook ids and secrets; the real ones come
/// from `webhook_rotate_secret` once seq-hooks lands).
pub fn token(len: usize, seed: u64) -> String {
    const ABC: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut x = seed ^ 0x9e37_79b9_7f4a_7c15;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            ABC[(x % ABC.len() as u64) as usize] as char
        })
        .collect()
}

/// "whsec_" then dots, then the last three characters (304).
pub fn masked(secret: &str) -> String {
    let tail: String = secret.chars().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect();
    format!("whsec_{}{tail}", "\u{2022}".repeat(8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_summaries_read_like_the_list() {
        let c = clock_hm;
        assert_eq!(Schedule::daily("08:00", true).summary(), format!("Weekdays {}", c(8, 0)));
        assert_eq!(Schedule::weekly(0, "09:00").summary(), format!("Mondays {}", c(9, 0)));
        assert_eq!(Schedule::daily("01:00", false).summary(), format!("Daily {}", c(1, 0)));
        assert_eq!(Schedule::daily("13:30", false).summary(), format!("Daily {}", c(13, 30)));
        let mut s = Schedule::daily("09:00", false);
        s.days = [true, false, true, false, false, false, false];
        assert_eq!(s.summary(), format!("Mo We {}", c(9, 0)));
        s.days = [false; 7];
        assert_eq!(s.summary(), format!("Never {}", c(9, 0)));
    }

    #[test]
    fn fixtures_match_the_list_reference() {
        let all = source().automations();
        assert_eq!(all.len(), 9);
        let subs: Vec<String> = all.iter().map(|a| a.trigger.summary()).collect();
        let c = clock_hm;
        let want: Vec<String> = [format!("Weekdays {}", c(8, 0)), format!("Mondays {}", c(9, 0)), format!("Daily {}", c(1, 0)), format!("Daily {}", c(9, 0))]
            .into_iter()
            .chain(["POST /hooks/uptime", "POST /hooks/vercel", "PR opened in website", "Merge to main", "Email to support@example.com"].map(String::from))
            .collect();
        assert_eq!(subs, want);
        let mut ids: Vec<&str> = all.iter().map(|a| a.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 9, "ids are unique");
        assert_eq!(source().templates().len(), 9);
    }

    #[test]
    fn nothing_connected_has_no_automations_and_the_sample_is_neutral() {
        assert!(Empty.automations().is_empty());
        assert_eq!(Empty.templates().len(), 9, "templates still offer a start");
        let mut words: Vec<String> = Vec::new();
        for a in Fixtures.automations() {
            words.extend([a.name.clone(), a.prompt.clone(), a.trigger.summary(), a.sandbox.clone(), a.post_to.clone()]);
            for r in &a.runs {
                words.extend([r.result.clone(), r.summary.clone(), r.when.clone(), r.title.clone()]);
                words.extend(r.steps.iter().map(|s| s.text.clone()));
            }
        }
        for t in Fixtures.templates() {
            words.extend([t.title.to_string(), t.blurb.to_string(), t.prompt.to_string()]);
        }
        let d = sample_draft();
        words.extend(d.messages.iter().map(|m| m.text.clone()));
        words.extend([d.card.name, d.card.prompt, d.card.sandbox]);
        words.extend(RUN_FROM.iter().map(|s| s.to_string()));
        words.extend(REPOS.iter().map(|s| s.to_string()));
        for w in &words {
            for banned in crate::pages::home::platform::BANNED {
                assert!(!w.contains(banned), "{w} has {banned}");
            }
            assert!(!w.contains('\u{2318}') && !w.starts_with("today") && !w.starts_with("yesterday"), "{w}");
        }
    }

    #[test]
    fn every_group_label_and_trigger_slug_round_trips() {
        for k in TriggerKind::ALL {
            assert_eq!(TriggerKind::from_slug(k.slug()), Some(k));
        }
        assert_eq!(TriggerKind::from_slug("nope"), None);
    }

    #[test]
    fn a_sentence_becomes_a_draft() {
        let d = draft_card_from("Watch the status page every morning and tell the channel if anything changes.");
        assert_eq!(d.trigger, Trigger::Schedule(Schedule::daily("09:00", false)));
        assert_eq!(d.runner, Runner::Pilot(Mark::Scout));
        assert_eq!(d.icon, "eye");
        assert_eq!(d.name, "Watch status page");
        let pr = draft_card_from("Review every pull request in website");
        assert_eq!(pr.trigger.kind(), TriggerKind::Git);
        assert_eq!(pr.runner, Runner::Model(Model::Sonnet45));
        let t = draft_card_from("Send me a churn digest every Friday at 4pm");
        assert_eq!(t.trigger, Trigger::Schedule(Schedule::weekly(4, "16:00")));
        assert_eq!(t.runner, Runner::Pilot(Mark::Shipper));
        assert_eq!(draft_card_from("Triage the support inbox").trigger.kind(), TriggerKind::Email);
        assert_eq!(draft_card_from("Brief me on weekdays at 7:30").trigger, Trigger::Schedule(Schedule::daily("07:30", true)));
        assert_eq!(name_from("   "), "New routine");
        assert_eq!(name_from("Review every pull request in website"), "Review every pull request");
        assert_eq!(name_from("Send me a churn digest every Friday at 4pm"), "Send churn digest");
        assert_eq!(name_from("please watch the status page each day."), "Watch status page");
    }

    fn values<'a>(kind: TriggerKind, s: &'a Schedule) -> FormValues<'a> {
        FormValues {
            name: "Watch",
            kind,
            schedule: s,
            filter: "",
            events: [true, false, false, false],
            branches: "main",
            address: "support@example.com",
            run_from: [true, false, false],
            ask_input: false,
            input_label: "",
            prompt: "Check it.",
        }
    }

    #[test]
    fn validation_names_each_missing_field_once() {
        let s = Schedule::daily("09:00", false);
        for k in TriggerKind::ALL {
            assert!(validate(&values(k, &s)).is_empty(), "{k:?} sample is valid");
        }
        let mut none = s.clone();
        none.days = [false; 7];
        let v = FormValues { name: " ", prompt: "", ..values(TriggerKind::Schedule, &none) };
        assert_eq!(validate(&v), vec![(Field::Name, "Add a name"), (Field::Days, "Pick at least one day"), (Field::Prompt, "Add a prompt")]);
        let hourly = Schedule { repeat: Repeat::Hourly, ..none.clone() };
        assert!(validate(&values(TriggerKind::Schedule, &hourly)).is_empty(), "hourly needs no days");
        let v = FormValues { filter: "invoice failed", ..values(TriggerKind::Webhook, &s) };
        assert_eq!(validate(&v), vec![(Field::Filter, "Write it as type == \"value\"")]);
        let v = FormValues { events: [false; 4], branches: "main release", ..values(TriggerKind::Git, &s) };
        assert_eq!(validate(&v), vec![(Field::Events, "Pick an event"), (Field::Branches, "Separate branches with commas")]);
        let v = FormValues { branches: " , ", ..values(TriggerKind::Git, &s) };
        assert_eq!(validate(&v), vec![(Field::Branches, "Add a branch")]);
        for bad in ["help", "help@example", "@example.com", "help@.com", "he lp@example.com"] {
            let v = FormValues { address: bad, ..values(TriggerKind::Email, &s) };
            assert_eq!(validate(&v), vec![(Field::Address, "Enter an email address")], "{bad}");
        }
        let v = FormValues { run_from: [false; 3], ask_input: true, ..values(TriggerKind::Manual, &s) };
        assert_eq!(validate(&v), vec![(Field::RunFrom, "Pick where to start it"), (Field::InputLabel, "Add a question")]);
    }

    #[test]
    fn messages_are_single_short_lines() {
        let s = Schedule { days: [false; 7], ..Schedule::daily("09:00", false) };
        let mut all = Vec::new();
        for k in TriggerKind::ALL {
            let v = FormValues {
                name: "",
                prompt: "",
                filter: "x",
                events: [false; 4],
                branches: "",
                address: "x",
                run_from: [false; 3],
                ask_input: true,
                ..values(k, &s)
            };
            all.extend(validate(&v));
        }
        assert!(all.len() >= 9);
        for (_, m) in all {
            assert!(!m.contains('\n') && m.len() <= 32 && !m.ends_with('.'), "{m}");
        }
    }

    #[test]
    fn slugs_are_unique_and_tokens_vary() {
        let taken = vec!["morning-brief".to_string(), "morning-brief-2".to_string()];
        assert_eq!(slug("Morning brief", &taken), "morning-brief-3");
        assert_eq!(slug("  Ship it!  ", &[]), "ship-it");
        assert_eq!(slug("!!!", &[]), "automation");
        assert_ne!(token(20, 1), token(20, 2));
        assert_eq!(token(20, 7).len(), 20);
        assert_eq!(masked("whsec_9f2c41d07e8b3kq"), "whsec_\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}3kq");
    }

    #[test]
    fn picker_has_forty_unique_icons_and_search_filters() {
        let mut names: Vec<&str> = PICKER_ICONS.iter().map(|(n, _)| *n).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 40);
        for (_, standin) in PICKER_ICONS {
            assert!(nova_kit::icons::path(standin).is_some(), "stand-in {standin} is embedded");
        }
        assert_eq!(search_icons("").len(), 40);
        assert_eq!(search_icons("git"), vec!["git-pull-request", "git-branch"]);
        assert_eq!(search_icons("pull req"), vec!["git-pull-request"]);
        assert!(search_icons("zzz").is_empty());
        assert_eq!(glyph("credit-card"), "credit-card");
        assert!(nova_kit::icons::path(glyph("webhook")).is_some());
    }

    #[test]
    fn a_described_automation_fills_its_fields() {
        let c = draft_card_from("every weekday at 9am New York time, run the deploy check on this PC and post results to #site-launch");
        let Trigger::Schedule(s) = &c.trigger else { panic!("a schedule: {:?}", c.trigger) };
        assert_eq!((s.repeat, s.days, s.time.as_str()), (Repeat::Daily, [true, true, true, true, true, false, false], "09:00"));
        assert_eq!(TIME_ZONES.iter().find(|(c, _)| *c == s.tz).map(|(_, z)| *z), Some("America/New_York"));
        assert_eq!((c.sandbox.as_str(), c.post_to.as_str()), (this_device(), "site-launch"));
        assert_eq!(draft_card_from("every morning in the cloud").sandbox, "Cloud");
    }

    #[test]
    fn times_and_clock() {
        let t = times();
        assert_eq!(t.len(), 48);
        assert_eq!(t[18], "09:00");
        assert_eq!(clock("09:00"), clock_hm(9, 0));
        assert_eq!(clock("13:30"), clock_hm(13, 30));
        assert_eq!(clock("00:30"), clock_hm(0, 30));
        assert_eq!(nova_kit::platform::clock_in(9, 0, false), "9:00 AM", "the 12 hour style");
    }
}
