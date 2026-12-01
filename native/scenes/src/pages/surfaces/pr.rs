//! R4 (Reason side panel, `~/dev/lanes/reason-ref/SOT.md` "Side panel", 02): the pane's first tab when the thread's
//! work can land. The sample draws its pull request; a thread of the person's that works in its own worktree draws
//! the same view as its branch, from its real changes. Status chip, where it lives, the title, the branch chips, files
//! and +/-, one ink Merge, then small pill tabs (Changes, Description, Checks) over the description.

use gpui::{div, App, ElementId, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{pill_tag, Button, Toggle};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_2, sp_3, sp_4, sp_5, sp_6, sp_8};
use gpui::prelude::FluentBuilder;
use nova_kit::{u, ActiveTheme};

use super::data::Workspace;
use super::{changes_of, tokens, update, PaneState, Tab};

/// The action row's words beside Merge.
pub const READY: &str = "Ready to merge after the gates";
/// BRAND.md "Card": a group of rows is one hairline at corners 16, no fill (PC audit ui-r1 row 10).
const GROUP_R: f32 = 16.0;

/// The PR view's sub-tabs, in order: Changes (it moves to the Changes tab), Description, then Checks and Reviews when
/// the request has them.
pub fn sub_tabs(checks: bool, reviews: bool) -> Vec<&'static str> {
    let mut v = vec!["Changes", "Description"];
    if checks {
        v.push("Checks");
    }
    if reviews {
        v.push("Reviews");
    }
    v
}
/// The dot before a check's state word.
const CHECK_DOT: f32 = 6.0;
/// The watch row's name and what a watch does (`seq_shell::pr_watch`: it tells the chat each change and sends the
/// thread's agent a fix on a failed check or a conflict, a bounded number of times; it never merges).
pub const WATCH: &str = "Watch until it lands";
/// One short line under it (two lines of helper text stood there).
pub const WATCH_LINE: &str = "Fixes failed checks and conflicts. Never merges.";
/// The most of a check's log the pane shows before it scrolls.
const LOG_H: f32 = 320.0;
/// What the log block says while `gh` reads.
pub const LOG_READING: &str = "Reading the log";

/// One check's log, open under the list: which row, and what was read (`None` while reading).
#[derive(Clone, Debug, PartialEq)]
pub struct CheckLog {
    pub row: usize,
    pub name: SharedString,
    pub url: SharedString,
    pub text: Option<Result<SharedString, SharedString>>,
}

/// The sample checks' logs: the failing one says what failed, as a test runner would.
pub fn sample_log(state: &str) -> &'static str {
    match state {
        "fail" => "== Run tests\nFAIL src/signup/EmailField.test.tsx\n  rejects an empty email\n    expected \"Enter your email\"\n    received nothing\n\nTests: 1 failed, 11 passed",
        "pending" => "== Run tests\nPASS src/signup/useSignup.test.ts\nRUNS src/signup/EmailField.test.tsx",
        _ => "== Run\nEvery step passed in 41s",
    }
}

/// How much of a review's words the pane draws.
const REVIEW_MAX: usize = 400;

/// Where a pull request stands, the most blocking fact first: what the status chip says, what the action row says
/// and which one button it offers. GitHub reports each of these (`gh pr view`); the pane never guesses one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Verdict {
    #[default]
    Ready,
    Merged,
    Closed,
    Conflicts,
    Failing,
    ChangesRequested,
    Draft,
    Running,
    NeedsReview,
}

impl Verdict {
    pub const ALL: [Verdict; 9] = [Verdict::Ready, Verdict::Merged, Verdict::Closed, Verdict::Conflicts, Verdict::Failing, Verdict::ChangesRequested, Verdict::Draft, Verdict::Running, Verdict::NeedsReview];

    /// `state` is open, draft, merged or closed; `mergeable` and `review` are GitHub's own words; `checks` is
    /// (all, failed, pending).
    pub fn of(state: &str, mergeable: &str, review: &str, checks: (u64, u64, u64)) -> Verdict {
        match state {
            "merged" => Verdict::Merged,
            "closed" => Verdict::Closed,
            _ if mergeable == "CONFLICTING" => Verdict::Conflicts,
            _ if checks.1 > 0 => Verdict::Failing,
            _ if review == "CHANGES_REQUESTED" => Verdict::ChangesRequested,
            "draft" => Verdict::Draft,
            _ if checks.2 > 0 => Verdict::Running,
            _ if review == "REVIEW_REQUIRED" => Verdict::NeedsReview,
            _ => Verdict::Ready,
        }
    }
    /// The status chip's word.
    pub fn status(self) -> &'static str {
        match self {
            Verdict::Merged => "Merged",
            Verdict::Closed => "Closed",
            Verdict::Conflicts => "Conflicts",
            Verdict::Failing => "Checks failing",
            Verdict::ChangesRequested => "Changes requested",
            Verdict::Draft => "Draft",
            Verdict::Running => "Checks running",
            Verdict::NeedsReview | Verdict::Ready => "Open",
        }
    }
    /// The action row's sentence; `None` when nothing can be done here (merged, closed).
    pub fn says(self, base: &str, checks: (u64, u64, u64)) -> Option<String> {
        let into = if base.is_empty() { "its base".to_string() } else { base.to_string() };
        let n = |k: u64, one: &str, many: &str| if k == 1 { format!("1 {one}") } else { format!("{k} {many}") };
        Some(match self {
            Verdict::Merged | Verdict::Closed => return None,
            Verdict::Conflicts => format!("This branch conflicts with {into}"),
            Verdict::Failing => format!("{} of {} failing", checks.1, n(checks.0, "check", "checks")),
            Verdict::ChangesRequested => "A reviewer asked for changes".into(),
            Verdict::Draft => "A draft is not ready".into(),
            Verdict::Running => format!("{} still running", n(checks.2, "check", "checks")),
            Verdict::NeedsReview => "Waiting for a review".into(),
            Verdict::Ready => READY.into(),
        })
    }
    /// The one thing to do when a merge cannot go ahead; `None` leaves Merge as the button.
    /// Whether there is anything left to watch: a merged or closed request has landed or gone.
    pub fn watchable(self) -> bool {
        !matches!(self, Verdict::Merged | Verdict::Closed)
    }

    pub fn fix(self) -> Option<&'static str> {
        match self {
            Verdict::Conflicts => Some("Resolve conflicts"),
            Verdict::Failing => Some("Fix the checks"),
            Verdict::ChangesRequested => Some("Address the review"),
            Verdict::Draft => Some("Mark ready"),
            _ => None,
        }
    }
}

thread_local! {
    static STAGED: std::cell::Cell<Verdict> = const { std::cell::Cell::new(Verdict::Ready) };
}

/// Scenes: the sample pull request stands at `v`.
pub fn stage(v: Verdict) {
    STAGED.with(|c| c.set(v));
}

thread_local! {
    /// The sample's failing check staged with its log open (scene 201l).
    static STAGED_LOG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Stage the sample pane on its Checks with the failing check's log open, or not.
pub fn stage_log(on: bool) {
    STAGED_LOG.with(|c| c.set(on));
}

/// What the view draws, sample or the person's.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    /// The tab's word: "PR #42" on the sample, "Branch" on the person's worktree.
    pub tab: SharedString,
    pub place: SharedString,
    pub title: SharedString,
    /// Base and head, when known.
    pub branches: Option<(SharedString, SharedString)>,
    pub when: Option<SharedString>,
    pub checks: Option<usize>,
    /// The status chip's word: the request's state as last known ("Checks failing" outranks "Open").
    pub status: SharedString,
    /// The action row's word; `None` hides the row — a merged or closed request cannot merge.
    pub action: Option<SharedString>,
    /// The request's URL, when one is known (its chip opens it).
    pub url: Option<SharedString>,
    pub description: SharedString,
    pub verdict: Verdict,
    /// Each check GitHub listed: its name, `pass`, `fail` or `pending`, and its own page (empty when unknown).
    pub rows: Vec<(SharedString, SharedString, SharedString)>,
    /// Each reviewer's latest review: who, GitHub's state word, what they wrote.
    pub reviews: Vec<(SharedString, SharedString, SharedString)>,
    /// Why `gh` could not read the request, when it could not.
    pub why: Option<SharedString>,
}

/// The sample's pull request (neutral words).
pub fn sample_head() -> Head {
    let v = STAGED.with(|c| c.get());
    let third = match v {
        Verdict::Failing => "fail",
        Verdict::Running => "pending",
        _ => "pass",
    };
    let rows: Vec<(SharedString, SharedString, SharedString)> = vec![("Build".into(), "pass".into(), "".into()), ("Lint".into(), "pass".into(), "".into()), ("EmailField tests".into(), third.into(), "".into())];
    let reviews: Vec<(SharedString, SharedString, SharedString)> = match v {
        Verdict::ChangesRequested => vec![("priya".into(), "CHANGES_REQUESTED".into(), "An empty email still passes. Check it on submit, then I will approve.".into())],
        Verdict::Merged | Verdict::Ready => vec![("priya".into(), "APPROVED".into(), "".into())],
        _ => vec![],
    };
    let checks = (3, (third == "fail") as u64, (third == "pending") as u64);
    Head {
        tab: "PR #42".into(),
        place: "harbor/site #42".into(),
        title: "Ship the signup form with an email field".into(),
        branches: Some(("main".into(), "signup-form".into())),
        when: Some("Opened 2 hours ago".into()),
        checks: Some(rows.len()),
        status: v.status().into(),
        action: v.says("main", checks).map(Into::into),
        url: None,
        description: "Adds an email field to the signup form and checks it on submit. The name stays optional.".into(),
        verdict: v,
        rows,
        reviews,
        why: None,
    }
}

/// The person's thread `title` working in a worktree of `folder`.
pub fn branch_head(title: &str, folder: Option<&str>) -> Head {
    Head {
        tab: "Branch".into(),
        place: folder.unwrap_or("This thread's worktree").to_string().into(),
        title: title.to_string().into(),
        branches: None,
        when: None,
        checks: None,
        status: "Open".into(),
        action: Some(READY.into()),
        url: None,
        description: "Merge lands this worktree in its branch after the project's gates.".into(),
        verdict: Verdict::Ready,
        rows: vec![],
        reviews: vec![],
        why: None,
    }
}

/// The status word for a stored or read state.
fn status_word(state: &str, failing: bool) -> &'static str {
    match state {
        "merged" => "Merged",
        "closed" => "Closed",
        "draft" => "Draft",
        _ if failing => "Checks failing",
        _ => "Open",
    }
}

/// `https://github.com/owner/repo/pull/9` draws as `owner/repo #9`; any other URL is itself.
fn repo_place(url: &str) -> SharedString {
    let mut parts = url.trim_end_matches('/').split('/');
    if let (Some(o), Some(r), Some(n)) = (parts.nth(3), parts.next(), parts.nth(1)) {
        if url.contains("/pull/") {
            return format!("{o}/{r} #{n}").into();
        }
    }
    url.to_string().into()
}

/// The head `gh pr view` just read (`thread_pr_status`); `None` for a state of none or unknown — the stored URL,
/// then the branch, stand in.
fn gh_head(r: &super::real::Real, v: &serde_json::Value) -> Option<Head> {
    let state = v["state"].as_str()?;
    if matches!(state, "none" | "unknown") {
        return None;
    }
    let n = v["number"].as_u64().unwrap_or(0);
    let url = v["url"].as_str().unwrap_or_default();
    let checks: Vec<u64> = v["checks"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).collect()).unwrap_or_default();
    let counts = (*checks.first().unwrap_or(&0), *checks.get(1).unwrap_or(&0), *checks.get(2).unwrap_or(&0));
    let all = counts.0;
    let verdict = Verdict::of(state, v["mergeable"].as_str().unwrap_or_default(), v["review"].as_str().unwrap_or_default(), counts);
    let rows = v["check_rows"]
        .as_array()
        .map(|a| a.iter().filter_map(|c| Some((c["name"].as_str()?.to_string().into(), c["state"].as_str()?.to_string().into(), c["url"].as_str().unwrap_or_default().to_string().into()))).collect())
        .unwrap_or_default();
    let reviews = v["reviews"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| Some((r["author"].as_str()?.to_string().into(), r["state"].as_str()?.to_string().into(), r["body"].as_str().unwrap_or_default().chars().take(REVIEW_MAX).collect::<String>().into())))
                .collect()
        })
        .unwrap_or_default();
    let title = v["title"].as_str().filter(|t| !t.is_empty()).unwrap_or(&r.title);
    let base = v["base"].as_str().unwrap_or_default();
    let head = v["head"].as_str().unwrap_or_default();
    let action = verdict.says(base, counts).map(Into::into);
    Some(Head {
        tab: format!("PR #{n}").into(),
        place: repo_place(url),
        title: title.to_string().into(),
        branches: (!base.is_empty() && !head.is_empty()).then(|| (base.into(), head.into())),
        when: v["created_at"].as_str().map(|d| format!("Opened {}", &d[..d.len().min(10)]).into()),
        checks: (all > 0).then_some(all as usize),
        status: verdict.status().into(),
        action,
        url: (!url.is_empty()).then(|| url.into()),
        description: v["body"].as_str().unwrap_or_default().chars().take(600).collect::<String>().into(),
        verdict,
        rows,
        reviews,
        why: None,
    })
}

/// The head a stored pull request URL draws before `gh` answers (or when it cannot): all that is known is the link
/// and its last read state, so that is all it claims.
fn stored_head(r: &super::real::Real) -> Option<Head> {
    let url = r.pr.as_ref()?;
    let state = r.pr_state.as_deref().unwrap_or("open");
    Some(Head {
        tab: "Pull request".into(),
        place: repo_place(url),
        title: r.title.clone(),
        branches: None,
        when: None,
        checks: None,
        status: status_word(state, false).into(),
        action: (!matches!(state, "merged" | "closed")).then(|| READY.into()),
        url: Some(url.clone()),
        description: url.as_str().into(),
        verdict: Verdict::of(state, "", "", (0, 0, 0)),
        rows: vec![],
        reviews: vec![],
        // gh could not answer: say why in its own plain words ("gh is not signed in"), never a silent stale pane.
        why: r.pr_status.as_ref().filter(|v| v["state"] == "unknown").and_then(|v| v["why"].as_str()).map(|w| w.to_string().into()),
    })
}

/// "3 files", "+30 -5" over `changes`.
pub fn totals(changes: &[super::data::Change]) -> (usize, usize, usize) {
    (changes.len(), changes.iter().map(|c| c.added).sum(), changes.iter().map(|c| c.removed).sum())
}

/// The head this pane draws, `None` when its work cannot land (no PR tab then): the read `gh` made, else the stored
/// URL's last state, else the branch the worktree is on.
/// What the meta row says about work the worktree holds and no commit does: a merge or a push would leave it behind.
pub fn uncommitted_line(changes: &[super::data::Change]) -> Option<String> {
    match changes.iter().filter(|c| c.uncommitted).count() {
        0 => None,
        1 => Some("1 file not committed".into()),
        n => Some(format!("{n} files not committed")),
    }
}

pub fn head(st: &Entity<PaneState>, cx: &App) -> Option<Head> {
    let p = st.read(cx);
    match &p.real {
        _ if p.sample => Some(sample_head()),
        Some(r) => r
            .pr_status
            .as_ref()
            .and_then(|v| gh_head(r, v))
            .or_else(|| stored_head(r))
            .or_else(|| r.worktree.then(|| branch_head(&r.title, r.folder.as_ref().and_then(|f| f.file_name()).and_then(|n| n.to_str())))),
        _ => None,
    }
}

pub fn view(st: &Entity<PaneState>, ws: &dyn Workspace, window: &mut Window, cx: &mut App) -> gpui::AnyElement {
    let t = cx.theme().clone();
    let s = tokens(cx);
    let Some(h) = head(st, cx) else { return div().into_any_element() };
    let ((files, plus, minus), loose) = match changes_of(st, ws, cx) {
        Some(Ok(all)) => (totals(&all), uncommitted_line(&all)),
        _ => ((0, 0, 0), None),
    };
    // Which of Description and Checks the pills show, for as long as the pane is drawn.
    let staged_log = STAGED_LOG.with(|c| c.get()) && st.read(cx).sample;
    let sub = window.use_keyed_state(ElementId::Name("pr-sub".into()), cx, move |_, _| staged_log as usize);
    let on_checks = *sub.read(cx) == 1 && !h.rows.is_empty();
    let on_reviews = *sub.read(cx) == 2 && !h.reviews.is_empty();
    let mut meta = div().debug_selector(|| "pr-meta".into()).flex().items_center().gap(u(sp_4));
    if let Some(w) = &h.when {
        meta = meta.child(label(w.clone(), Role::META, t.text3));
    }
    meta = meta
        .child(label(if files == 1 { "1 file".to_string() } else { format!("{files} files") }, Role::META, t.text3))
        .child(label(format!("+{plus}"), Role::META, s.ok_diff).debug_selector(|| "pr-plus".into()))
        .child(label(format!("\u{2212}{minus}"), Role::META, s.bad_diff));
    if let Some(line) = loose {
        meta = meta.child(label(line, Role::META, t.warn).debug_selector(|| "pr-uncommitted".into()));
    }
    let mut branches = div().flex().items_center().gap(u(sp_3));
    if let Some((base, head)) = &h.branches {
        branches = branches.debug_selector(|| "pr-branches".into()).child(pill_tag(base.clone(), None, cx)).child(label("\u{2190}", Role::META, t.text3)).child(pill_tag(head.clone(), None, cx));
    }
    // One ink button (Reason, rule 2): Merge when it can go ahead, else the one thing that unblocks it, which hands
    // the request to a session. A draft keeps Merge, dimmed, so the row still says what will be there.
    let mut acts = div().flex().items_center().gap(u(sp_3));
    match h.verdict.fix() {
        Some(fix) => {
            let st_work = st.clone();
            let draft = h.verdict == Verdict::Draft;
            acts = acts.child(div().debug_selector(|| "pr-work".into()).child(Button::primary("pr-work", fix).on_click(move |_, w, cx| if draft { mark_ready(&st_work, cx) } else { work_on(&st_work, w, cx) })));
        }
        None => {
            if h.url.is_some() {
                let st_work = st.clone();
                acts = acts.child(
                    div()
                        .debug_selector(|| "pr-work".into())
                        .child(Button::secondary("pr-work", "Work on this").on_click(move |_, w, cx| work_on(&st_work, w, cx))),
                );
            }
            acts = acts.child({
                let st = st.clone();
                div().debug_selector(|| "pr-merge".into()).child(Button::primary("pr-merge", "Merge").on_click(move |_, _, cx| super::frame::merge(&st, cx)))
            });
        }
    }
    // PC audit ui-r1 row 10: the sub-tabs are the kit's segments, the picked one the selected grey (they were chips, the
    // picked one outlined).
    let names = sub_tabs(h.checks.is_some(), !h.reviews.is_empty());
    let picked = if on_checks { "Checks" } else if on_reviews { "Reviews" } else { "Description" };
    let counts: Vec<Option<SharedString>> = names
        .iter()
        .map(|n| match *n {
            "Changes" => Some(files.to_string().into()),
            "Checks" => h.checks.map(|c| c.to_string().into()),
            "Reviews" => Some(h.reviews.len().to_string().into()),
            _ => None,
        })
        .collect();
    let (pick_st, pick_sub, rows_known, page) = (st.clone(), sub.clone(), !h.rows.is_empty(), h.url.clone());
    let on_pick = names.clone();
    let pills = div().debug_selector(|| "pr-tabs".into()).flex().child(
        nova_kit::controls::Segmented::view("pr-sub", names.clone(), names.iter().position(|n| *n == picked).unwrap_or(1))
            .counts(counts)
            .on_change(move |i, w, cx| match on_pick[i] {
                "Changes" => update(&pick_st, w, cx, |s| s.tab = Tab::Changes),
                // The checks GitHub listed open here; a request whose rows are not known opens its page instead.
                "Checks" if !rows_known => {
                    if let Some(u) = page.clone() {
                        cx.open_url(u.as_ref())
                    }
                }
                n => {
                    pick_sub.update(cx, |on, _| *on = if n == "Checks" { 1 } else if n == "Reviews" { 2 } else { 0 });
                    w.refresh();
                }
            }),
    );
    let ink = match h.verdict {
        Verdict::Merged => t.merged,
        Verdict::Closed | Verdict::Draft => t.text3,
        Verdict::Conflicts | Verdict::Failing => s.bad_diff,
        Verdict::ChangesRequested | Verdict::Running => t.warn,
        Verdict::NeedsReview | Verdict::Ready => t.ok,
    };
    let staged_row = h.rows.iter().position(|r| r.1.as_ref() == "fail").filter(|_| staged_log).map(|i| CheckLog { row: i, name: h.rows[i].0.clone(), url: SharedString::default(), text: Some(Ok(sample_log("fail").into())) });
    let log = window.use_keyed_state(ElementId::Name("pr-log".into()), cx, move |_, _| staged_row);
    let open_log = log.read(cx).clone().filter(|l| l.row < h.rows.len());
    let under = if on_checks {
        let mut list = div().debug_selector(|| "pr-checks".into()).flex().flex_col().rounded(u(GROUP_R)).border(u(0.5)).border_color(t.hairline);
        for (i, (name, state, url)) in h.rows.iter().enumerate() {
            let (word, ink) = match state.as_ref() {
                "pass" => ("Passed", t.ok),
                "fail" => ("Failed", s.bad_diff),
                _ => ("Running", t.warn),
            };
            // A row opens its log under the list; the same row again closes it.
            let lit = open_log.as_ref().is_some_and(|l| l.row == i);
            let (log_st, real, row_name, row_url, row_state) = (log.clone(), st.read(cx).real.as_ref().map(|r| (r.api.clone(), r.thread_id)), name.clone(), url.clone(), state.clone());
            let can_open = real.is_none() || !url.is_empty();
            list = list.child(
                div()
                    .id(ElementId::NamedInteger("pr-check".into(), i as u64))
                    .debug_selector(move || format!("pr-check-{i}"))
                    // A check with a page of its own opens it: the log lives there.
                    .when(lit, |d| d.bg(t.hover))
                    .when(can_open, |d| {
                        d.cursor_pointer().hover(|d| d.bg(t.hover)).on_click(move |_, w, cx| {
                            let closing = log_st.read(cx).as_ref().is_some_and(|l| l.row == i);
                            let sample = real.is_none().then(|| Ok(SharedString::from(sample_log(row_state.as_ref()))));
                            log_st.update(cx, |l, _| *l = (!closing).then(|| CheckLog { row: i, name: row_name.clone(), url: row_url.clone(), text: sample }));
                            w.refresh();
                            if let (false, Some(real)) = (closing, real.clone()) {
                                read_log(real, log_st.clone(), i, row_url.to_string(), cx);
                            }
                        })
                    })
                    .px(u(sp_5))
                    .py(u(sp_3))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(u(sp_4))
                    .when(i > 0, |d| d.border_t(u(0.5)).border_color(t.hairline))
                    .child(label(name.clone(), Role::BODY, t.text1).min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis())
                    .child(div().flex_none().flex().items_center().gap(u(sp_2)).child(div().flex_none().size(u(CHECK_DOT)).rounded_full().bg(ink)).child(label(word, Role::META, t.text2))),
            );
        }
        let mut col = div().flex().flex_col().gap(u(sp_4)).child(list);
        if let Some(l) = open_log {
            let closer = log.clone();
            let page = l.url.clone();
            let head = div()
                .flex()
                .items_center()
                .justify_between()
                .gap(u(sp_4))
                .child(label(format!("{} log", l.name), Role::SECONDARY, t.text1).min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis())
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(u(sp_3))
                        .when(!page.is_empty(), |d| d.child(div().debug_selector(|| "pr-log-page".into()).child(Button::frequent("pr-log-page", "Open on GitHub", nova_kit::controls::ButtonKind::Secondary).icon("external").on_click(move |_, _, cx| cx.open_url(page.as_ref())))))
                        .child(div().debug_selector(|| "pr-log-close".into()).child(Button::frequent("pr-log-close", "Close", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, w, cx| {
                            closer.update(cx, |l, _| *l = None);
                            w.refresh();
                        }))),
                );
            let body: gpui::AnyElement = match &l.text {
                None => label(LOG_READING, Role::META, t.text3).into_any_element(),
                Some(Err(why)) => label(why.clone(), Role::META, t.text2).debug_selector(|| "pr-log-why".into()).into_any_element(),
                Some(Ok(text)) => {
                    let mut lines = div().flex().flex_col();
                    for line in text.lines() {
                        // A step's name stands apart from what it printed.
                        lines = lines.child(match line.strip_prefix("== ") {
                            Some(step) => label(step.to_string(), super::widgets::TEXT12, t.text3).pt(u(sp_2)).pb(u(sp_2)),
                            None => label(if line.is_empty() { " ".to_string() } else { line.to_string() }, super::widgets::MONO12, t.text1).whitespace_nowrap(),
                        });
                    }
                    div().id("pr-log-scroll").debug_selector(|| "pr-log-text".into()).max_h(u(LOG_H)).overflow_scroll().child(lines).into_any_element()
                }
            };
            col = col.child(
                div()
                    .debug_selector(|| "pr-log".into())
                    .px(u(sp_5))
                    .py(u(sp_4))
                    .flex()
                    .flex_col()
                    .gap(u(sp_3))
                    .rounded(u(nova_kit::units::radius::CARD))
                    .bg(s.well)
                    .child(head)
                    .child(body),
            );
        }
        col
    } else if on_reviews {
        let mut list = div().debug_selector(|| "pr-reviews".into()).flex().flex_col().rounded(u(GROUP_R)).border(u(0.5)).border_color(t.hairline);
        for (i, (who, state, body)) in h.reviews.iter().enumerate() {
            let (word, ink) = review_word(state, &t, s.bad_diff);
            let head = div().flex().items_center().justify_between().gap(u(sp_4)).child(label(who.clone(), Role::NAME, t.text1)).child(div().flex_none().flex().items_center().gap(u(sp_2)).child(div().flex_none().size(u(CHECK_DOT)).rounded_full().bg(ink)).child(label(word, Role::META, t.text2)));
            list = list.child(
                div()
                    .debug_selector(move || format!("pr-review-{i}"))
                    .px(u(sp_5))
                    .py(u(sp_4))
                    .when(i > 0, |d| d.border_t(u(0.5)).border_color(t.hairline))
                    .child(nova_kit::controls::card::title_detail(head, (!body.is_empty()).then(|| label(body.clone(), Role::BODY, t.text2)))),
            );
        }
        list
    } else {
        div().min_w_0().child(label(h.description.clone(), Role::BODY, t.text2).whitespace_normal().debug_selector(|| "pr-description".into()))
    };
    let mut body = div()
        .debug_selector(|| "pr-view".into())
        .size_full()
        .px(u(sp_8))
        .py(u(sp_6))
        .flex()
        .flex_col()
        .gap(u(sp_5))
        // State in words, in its colour, no dot (BRAND 2; PC audit ui-r1 row 10).
        .child(div().flex().child(label(h.status.clone(), Role::NAME, ink).debug_selector(|| "pr-status".into())))
        .child(div().flex().flex_col().gap(u(sp_3)).child(label(h.place.clone(), Role::META, t.text3)).child(label(h.title.clone(), Role::PAGE_TITLE, t.text1).debug_selector(|| "pr-title".into())))
        .child(branches)
        .child(meta);
    if let Some(action) = &h.action {
        body = body.child(
            div()
                .debug_selector(|| "pr-action-row".into())
                .px(u(sp_5))
                .py(u(sp_3))
                .flex()
                .items_center()
                .justify_between()
                .gap(u(sp_4))
                // A grey card (BRAND "Card": fill, corners 20, no line); it was a white card with a hairline.
                .rounded(u(nova_kit::units::radius::CARD))
                .bg(t.fill)
                // Walk r3 TX: at Large in a narrow pane the words wrap and the button keeps its size inside the card.
                .child(label(action.clone(), Role::SECONDARY, t.text2).whitespace_normal().flex_shrink(1.).min_w_0())
                .child(acts.flex_none()),
        );
    }
    if h.verdict.watchable() {
        // The switch reads the store once per thread and then keeps what the last answer said.
        let real = st.read(cx).real.as_ref().map(|r| (r.api.clone(), r.thread_id));
        let tid = real.as_ref().map(|r| r.1).unwrap_or(0);
        let seed = real.clone();
        let watching = window.use_keyed_state(ElementId::Name(format!("pr-watch-{tid}").into()), cx, move |_, _| {
            seed.and_then(|(api, id)| api.thread_pr_watch_state(id).ok()).and_then(|v| v["watching"].as_bool()).unwrap_or(false)
        });
        let on = *watching.read(cx);
        let state = watching.clone();
        let toggle = Toggle::new("pr-watch-sw", on).on_change(move |on, w, cx| {
            state.update(cx, |v, _| *v = on);
            w.refresh();
            watch(real.clone(), state.clone(), on, cx);
        });
        body = body.child(
            div()
                .debug_selector(|| "pr-watch".into())
                .px(u(sp_5))
                .py(u(sp_3))
                .flex()
                .items_center()
                .justify_between()
                .gap(u(sp_5))
                .rounded(u(nova_kit::units::radius::CARD))
                .bg(t.fill)
                .child(nova_kit::controls::card::title_detail(label(WATCH, Role::SECONDARY, t.text1), Some(label(WATCH_LINE, Role::META, t.text3).whitespace_normal().debug_selector(|| "pr-watch-line".into()))).flex_1().min_w_0())
                .child(div().flex_none().debug_selector(|| "pr-watch-sw".into()).child(toggle)),
        );
    }
    if let Some(why) = &h.why {
        body = body.child(label(unread_line(why), Role::META, t.text3).debug_selector(|| "pr-why".into()));
    }
    body
        .child(div().mt(u(sp_3)).child(pills))
        .child(div().mt(u(sp_4)).child(under))
        .into_any_element()
}

/// A review's state in the pane's words, with its dot.
fn review_word(state: &str, t: &nova_kit::Theme, bad: gpui::Hsla) -> (&'static str, gpui::Hsla) {
    match state {
        "APPROVED" => ("Approved", t.ok),
        "CHANGES_REQUESTED" => ("Asked for changes", bad),
        "DISMISSED" => ("Dismissed", t.text3),
        "PENDING" => ("Pending", t.warn),
        _ => ("Commented", t.text3),
    }
}

/// The line under the action row when `gh` could not read the request: its own reason, then what the pane shows.
pub fn unread_line(why: &str) -> String {
    format!("Could not read this from GitHub: {}. Showing it as it was last read.", why.trim().trim_end_matches('.'))
}

/// "Mark ready" (`pr_mark_ready`): gh marks the draft ready and the pane redraws from the fresh read; a refusal says why.
fn mark_ready(st: &Entity<PaneState>, cx: &mut App) {
    use nova_kit::overlays::{toast, Toast};
    let Some((api, id)) = st.read(cx).real.as_ref().map(|r| (r.api.clone(), r.thread_id)) else { return };
    let st = st.clone();
    cx.spawn(async move |cx| {
        let done = nova_data::seq_shell::rt::spawn(async move { api.pr_mark_ready(id).await }).await.unwrap_or_else(|e| Err(e.to_string()));
        cx.update(|cx| match done {
            Ok(v) => {
                st.update(cx, |p, cx| {
                    if let Some(r) = p.real.as_mut() {
                        r.pr_status = Some(v);
                    }
                    cx.notify();
                });
                cx.refresh_windows();
            }
            Err(e) => toast(Toast::error(e), cx),
        });
    })
    .detach();
}

/// Reads check `row`'s log (`pr_check_log`) and puts it in the open block, unless another row was opened meanwhile.
fn read_log(real: (std::sync::Arc<nova_data::Api>, i64), log: Entity<Option<CheckLog>>, row: usize, url: String, cx: &mut App) {
    let (api, id) = real;
    cx.spawn(async move |cx| {
        let read = nova_data::seq_shell::rt::spawn(async move { api.pr_check_log(id, url).await }).await.unwrap_or_else(|e| Err(e.to_string()));
        let text = read.map(|v| SharedString::from(v["log"].as_str().unwrap_or("").to_string())).map_err(SharedString::from);
        cx.update(|cx| {
            log.update(cx, |l, _| {
                if let Some(l) = l.as_mut().filter(|l| l.row == row) {
                    l.text = Some(text);
                }
            });
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Start or stop the watch (`thread_pr_watch`); the switch then shows what the store answered, and a refusal says
/// why and puts the switch back. The sample has no thread, so its switch only turns.
fn watch(real: Option<(std::sync::Arc<nova_data::Api>, i64)>, state: Entity<bool>, on: bool, cx: &mut App) {
    use nova_kit::overlays::{toast, Toast};
    let Some((api, id)) = real else { return };
    cx.spawn(async move |cx| {
        let done = nova_data::seq_shell::rt::spawn(async move { api.thread_pr_watch(id, on).await }).await.unwrap_or_else(|e| Err(e.to_string()));
        cx.update(|cx| {
            let now = match done {
                Ok(v) => v["watching"].as_bool().unwrap_or(on),
                Err(e) => {
                    toast(Toast::error(e), cx);
                    !on
                }
            };
            state.update(cx, |v, _| *v = now);
            cx.refresh_windows();
        });
    })
    .detach();
}

/// "Work on this" (`work_on_pr`): the chat the store seeded for the request opens as its channel; a failure says
/// why and goes nowhere.
fn work_on(st: &Entity<PaneState>, window: &mut Window, cx: &mut App) {
    use nova_kit::overlays::{toast, Toast};
    let Some((api, id)) = st.read(cx).real.as_ref().map(|r| (r.api.clone(), r.thread_id)) else { return };
    let Some(nova) = window.root::<crate::Nova>().flatten() else { return };
    cx.spawn(async move |cx| {
        let made = nova_data::seq_shell::rt::spawn(async move { api.work_on_pr(id).await }).await.unwrap_or_else(|e| Err(e.to_string()));
        match made {
            Ok(v) => {
                if let Some(tid) = v["thread_id"].as_i64() {
                    cx.update(|cx| {
                        nova.update(cx, move |n, cx| {
                            n.route = nova_shell::Route::Channel(crate::real::thread_key(tid).into());
                            cx.notify();
                        });
                    });
                }
            }
            Err(e) => {
                cx.update(|cx| toast(Toast::error(e), cx));
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::super::{real_route, thread_route, Open};
    use super::*;

    #[test]
    fn the_heads_and_totals_read_their_source() {
        let c = |a, r| super::super::data::Change { path: "a".into(), added: a, removed: r, hunks: vec![], uncommitted: false };
        assert_eq!(totals(&[c(11, 1), c(10, 0), c(9, 4)]), (3, 30, 5));
        let loose = |n: usize| -> Vec<_> { (0..3).map(|i| super::super::data::Change { uncommitted: i < n, ..c(1, 0) }).collect() };
        assert_eq!(uncommitted_line(&loose(0)), None, "a clean worktree says nothing");
        assert_eq!(uncommitted_line(&loose(1)).as_deref(), Some("1 file not committed"));
        assert_eq!(uncommitted_line(&loose(3)).as_deref(), Some("3 files not committed"));
        let v = nova_data::serde_json::json!({"patch": "", "files": [{"path": "a.rs", "added": 1, "removed": 0, "uncommitted": true}, {"path": "b.rs", "added": 2, "removed": 0, "uncommitted": false}]});
        assert_eq!(uncommitted_line(&super::super::real::worktree_changes(&v)).as_deref(), Some("1 file not committed"), "read from the worktree's own answer");
        assert_eq!(sample_head().tab.as_ref(), "PR #42");
        let b = branch_head("Fix signup", Some("site"));
        assert_eq!((b.tab.as_ref(), b.place.as_ref(), b.branches.is_none(), b.checks.is_none()), ("Branch", "site", true, true), "the person's branch claims no PR, base or checks it does not know");
        assert_eq!(repo_place("https://github.com/harbor/site/pull/9").as_ref(), "harbor/site #9");
        assert_eq!(repo_place("https://example.test/x/pull/9").as_ref(), "https://example.test/x/pull/9");
        for (state, failing, want) in [("merged", false, "Merged"), ("open", true, "Checks failing"), ("draft", false, "Draft"), ("open", false, "Open")] {
            assert_eq!(status_word(state, failing), want, "{state}");
        }
    }

    /// The most blocking fact wins, every state says something or nothing can be done, and a blocked merge offers
    /// exactly one way out in place of Merge.
    #[test]
    fn the_verdict_ranks_what_blocks_a_merge() {
        use Verdict as V;
        for (state, mergeable, review, checks, want) in [
            ("merged", "CONFLICTING", "CHANGES_REQUESTED", (3, 1, 1), V::Merged),
            ("closed", "CONFLICTING", "", (3, 1, 0), V::Closed),
            ("open", "CONFLICTING", "CHANGES_REQUESTED", (3, 1, 1), V::Conflicts),
            ("draft", "CONFLICTING", "", (0, 0, 0), V::Conflicts),
            ("open", "MERGEABLE", "CHANGES_REQUESTED", (3, 1, 1), V::Failing),
            ("open", "MERGEABLE", "CHANGES_REQUESTED", (3, 0, 1), V::ChangesRequested),
            ("draft", "MERGEABLE", "", (3, 0, 1), V::Draft),
            ("open", "UNKNOWN", "REVIEW_REQUIRED", (3, 0, 1), V::Running),
            ("open", "MERGEABLE", "REVIEW_REQUIRED", (3, 0, 0), V::NeedsReview),
            ("open", "MERGEABLE", "APPROVED", (3, 0, 0), V::Ready),
            ("open", "", "", (0, 0, 0), V::Ready),
        ] {
            assert_eq!(V::of(state, mergeable, review, checks), want, "{state} {mergeable} {review} {checks:?}");
        }
        for v in V::ALL {
            let says = v.says("main", (3, 1, 2));
            assert_eq!(says.is_none(), matches!(v, V::Merged | V::Closed), "{v:?}: only a finished request has no action row");
            assert!(!v.status().is_empty());
            if let Some(fix) = v.fix() {
                // Contract changed Nov 19: a draft's one way out is Mark ready (`gh pr ready`), not a dimmed Merge.
                assert!(matches!(v, V::Conflicts | V::Failing | V::ChangesRequested | V::Draft), "{v:?} offers {fix}");
            }
        }
        assert_eq!(V::Failing.says("main", (3, 1, 0)).unwrap(), "1 of 3 checks failing");
        assert_eq!(V::Running.says("main", (3, 0, 1)).unwrap(), "1 check still running");
        assert_eq!(V::Conflicts.says("main", (0, 0, 0)).unwrap(), "This branch conflicts with main");
        assert_eq!(V::Conflicts.says("", (0, 0, 0)).unwrap(), "This branch conflicts with its base");
    }

    #[test]
    fn a_review_reads_in_plain_words_and_a_refusal_as_a_sentence() {
        let t = nova_kit::Theme::light();
        let bad = t.bad;
        let words: Vec<_> = ["APPROVED", "CHANGES_REQUESTED", "DISMISSED", "PENDING", "COMMENTED", "anything"].iter().map(|s| review_word(s, &t, bad).0).collect();
        assert_eq!(words, ["Approved", "Asked for changes", "Dismissed", "Pending", "Commented", "Commented"]);
        assert_eq!(unread_line("gh is not signed in"), "Could not read this from GitHub: gh is not signed in. Showing it as it was last read.");
        assert!(sample_log("fail").contains("1 failed") && sample_log("pass").starts_with("== "), "each sample log names its step");
        assert_eq!(unread_line("gh is not installed."), "Could not read this from GitHub: gh is not installed. Showing it as it was last read.");
    }

    /// PC audit ui-r1 row 10 (201p): the state reads in words with no dot; the action and watch rows are grey cards
    /// (fill, no line), not white cards with a hairline; the picked sub-tab is a kit segment, not an outlined pill.
    #[gpui::test]
    fn the_pr_view_says_its_state_in_words_on_grey_cards_with_segments(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        stage(Verdict::Ready);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(thread_route(&Open::Pr), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let scale = vcx.update(|w, _| w.scale_factor());
        let quads = vcx.update(|w, _| w.painted_quads());
        let fill = vcx.update(|_, cx| gpui::Background::from(cx.theme().fill));
        let inside = |b: gpui::Bounds<gpui::Pixels>, q: &gpui::Quad| {
            let (x, y) = (q.bounds.origin.x.0 / scale, q.bounds.origin.y.0 / scale);
            x >= f32::from(b.left()) - 0.5 && y >= f32::from(b.top()) - 0.5 && x + q.bounds.size.width.0 / scale <= f32::from(b.right()) + 0.5 && y + q.bounds.size.height.0 / scale <= f32::from(b.bottom()) + 0.5
        };
        let same = |b: gpui::Bounds<gpui::Pixels>, q: &gpui::Quad| inside(b, q) && (q.bounds.size.width.0 / scale - f32::from(b.size.width)).abs() < 1.0;
        let status = vcx.debug_bounds("pr-status").expect("the state");
        let dots = quads.iter().filter(|q| inside(status, q) && q.background != gpui::Background::from(gpui::hsla(0., 0., 0., 0.))).count();
        assert_eq!(dots, 0, "the state is words alone: no dot, no chip");
        for sel in ["pr-action-row", "pr-watch"] {
            let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} draws"));
            let own: Vec<_> = quads.iter().filter(|q| same(b, q)).collect();
            assert!(own.iter().any(|q| q.background == fill), "control: {sel} is filled grey");
            assert!(own.iter().all(|q| q.border_widths.top.0 == 0.0), "{sel}: a grey card has no line");
        }
        assert!(sub_tab(vcx, "Description").is_some(), "the sub-tabs are the kit's segments");
        stage(Verdict::Ready);
    }

    /// 201p: under "Watch until it lands" the row explained itself in two lines. At the scene's own
    /// window and the default text size, what a watch does is one line or none.
    #[gpui::test]
    fn the_watch_row_says_what_it_does_in_one_line(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext as _;
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        stage(Verdict::Ready);
        let scene = crate::registry::find("201p").expect("201p");
        let size = gpui::size(gpui::px(scene.width), gpui::px(scene.height));
        let opts = gpui::WindowOptions { window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), size))), ..Default::default() };
        let window = cx.update(|cx| cx.open_window(opts, |_, cx| cx.new(|_| crate::Nova::new((scene.route)(), nova_shell::Chrome::Mac))).unwrap());
        let vcx = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("pr-watch").is_some(), "control: 201p draws the watch row");
        if let Some(line) = vcx.debug_bounds("pr-watch-line") {
            let one = nova_kit::typeface::line_px(Role::META);
            assert!(f32::from(line.size.height) <= one + 0.5, "one line under the watch row: {line:?}, a line is {one}");
        }
        stage(Verdict::Ready);
    }

    /// The sample request's sub-tab `name`, as the kit's segment draws it.
    fn sub_tab(vcx: &mut gpui::VisualTestContext, name: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
        let h = sample_head();
        let i = sub_tabs(h.checks.is_some(), !h.reviews.is_empty()).iter().position(|n| *n == name)?;
        vcx.debug_bounds(Box::leak(format!("pr-sub-seg{i}").into_boxed_str()))
    }

    /// A blocked request draws its one way out and no Merge; a ready one draws Merge; the Checks pill lists every
    /// check in the pane and Description brings the words back.
    #[gpui::test]
    fn a_blocked_request_offers_its_fix_and_the_checks_open_in_the_pane(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        for v in Verdict::ALL {
            stage(v);
            let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(thread_route(&Open::Pr), nova_shell::Chrome::Mac));
            vcx.run_until_parked();
            assert!(vcx.debug_bounds("pr-status").is_some(), "{v:?}: the status chip draws");
            let (work, merge, row) = (vcx.debug_bounds("pr-work").is_some(), vcx.debug_bounds("pr-merge").is_some(), vcx.debug_bounds("pr-action-row").is_some());
            assert_eq!(row, v.says("main", (3, 0, 0)).is_some(), "{v:?}: the action row");
            assert_eq!(work, v.fix().is_some(), "{v:?}: the fix is drawn only when a merge is blocked");
            assert_eq!(merge, row && v.fix().is_none(), "{v:?}: Merge is drawn only when nothing stands in its way");
            let pill = sub_tab(vcx, "Checks").expect("the Checks segment");
            vcx.simulate_click(pill.center(), gpui::Modifiers::none());
            vcx.run_until_parked();
            assert!(vcx.debug_bounds("pr-checks").is_some() && vcx.debug_bounds("pr-description").is_none(), "{v:?}: the checks open in the pane");
            for i in 0..sample_head().rows.len() {
                let sel: &'static str = Box::leak(format!("pr-check-{i}").into_boxed_str());
                assert!(vcx.debug_bounds(sel).is_some(), "{v:?}: check {i} is listed");
            }
            // A check opens its log under the list, inside the pane; the same row closes it.
            let row = vcx.debug_bounds("pr-check-2").expect("the third check");
            vcx.simulate_click(row.center(), gpui::Modifiers::none());
            vcx.run_until_parked();
            let (block, text, view) = (vcx.debug_bounds("pr-log").expect("the log opens"), vcx.debug_bounds("pr-log-text").expect("its text"), vcx.debug_bounds("pr-view").unwrap());
            assert!(block.top() >= vcx.debug_bounds("pr-checks").unwrap().bottom() && block.right() <= view.right(), "{v:?}: under the list, inside the pane");
            assert!(text.size.height <= gpui::px(LOG_H) && text.right() <= block.right(), "{v:?}: the log scrolls in its block");
            let row = vcx.debug_bounds("pr-check-2").unwrap();
            vcx.simulate_click(row.center(), gpui::Modifiers::none());
            vcx.run_until_parked();
            assert!(vcx.debug_bounds("pr-log").is_none(), "{v:?}: the same row closes it");
            let back = sub_tab(vcx, "Description").expect("the Description segment");
            vcx.simulate_click(back.center(), gpui::Modifiers::none());
            vcx.run_until_parked();
            assert!(vcx.debug_bounds("pr-description").is_some() && vcx.debug_bounds("pr-checks").is_none(), "{v:?}: Description is back");
            // A request still in play can be watched; one that landed or closed has no switch. The switch turns.
            assert_eq!(vcx.debug_bounds("pr-watch").is_some(), v.watchable(), "{v:?}: the watch row");
            if let Some(sw) = vcx.debug_bounds("pr-watch-sw") {
                let line = vcx.debug_bounds("pr-watch-line").expect("what a watch does");
                assert!(line.right() <= sw.left(), "{v:?}: the words stop before the switch");
            }
            // The reviewers' words open in the pane when there are any, and only then.
            let has = !sample_head().reviews.is_empty();
            assert_eq!(sub_tab(vcx, "Reviews").is_some(), has, "{v:?}: the Reviews segment");
            if let Some(pill) = sub_tab(vcx, "Reviews") {
                vcx.simulate_click(pill.center(), gpui::Modifiers::none());
                vcx.run_until_parked();
                assert!(vcx.debug_bounds("pr-reviews").is_some() && vcx.debug_bounds("pr-review-0").is_some(), "{v:?}: the reviews are listed");
            }
        }
        stage(Verdict::Ready);
    }

    /// R4: the sample pane opens its PR tab first; Merge lives in the PR view (not twice in the header); Changes in its
    /// pill tabs moves to the Changes tab, where the header Merge is back. A thread with no worktree has no PR tab.
    #[gpui::test]
    fn the_pr_tab_leads_and_owns_merge(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(thread_route(&Open::Pr), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        let (pr, changes) = (vcx.debug_bounds("pane-tab-PR #42").expect("the PR tab"), vcx.debug_bounds("pane-tab-Changes").expect("Changes"));
        assert!(pr.left() < changes.left(), "the PR tab comes first");
        for sel in ["pr-view", "pr-status", "pr-title", "pr-branches", "pr-merge", "pr-tabs", "pr-description"] {
            assert!(vcx.debug_bounds(sel).is_some(), "{sel} draws");
        }
        assert!(vcx.debug_bounds("pane-merge").is_none(), "one Merge: the PR view's");
        let to = sub_tab(vcx, "Changes").expect("the Changes segment");
        vcx.simulate_click(to.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("pr-view").is_none(), "the pill opened Changes");
        assert!(vcx.debug_bounds("pane-merge").is_some(), "the header Merge is back off the PR tab");

        let booted = nova_data::testing::boot_temp("surfaces-pr-tab");
        let id = vcx.update(|_, cx| {
            nova_data::install(booted, cx);
            nova_data::api(cx).unwrap().store.lock().unwrap().create_thread("Plain thread", "claude", None).unwrap()
        });
        vcx.update(|_, cx| nova.update(cx, |n, cx| {
            n.route = real_route(id, &Open::Changes);
            cx.notify();
        }));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("pane-tab-Changes").is_some(), "the person's pane draws");
        assert!(vcx.debug_bounds("pane-tab-Branch").is_none() && vcx.debug_bounds("pane-tab-PR #42").is_none(), "no worktree, no PR tab");
    }

    /// The PR the session left draws from the store while `gh` cannot answer: the tab is the pull request, the place
    /// is its repository, the status chip its last read state, and the description claims no more than the URL.
    #[gpui::test]
    fn a_thread_with_a_stored_pr_draws_it(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.executor().allow_parking();
        let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(thread_route(&Open::Changes), nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        let booted = nova_data::testing::boot_temp("surfaces-pr-real");
        let id = vcx.update(|_, cx| {
            nova_data::install(booted, cx);
            let api = nova_data::api(cx).unwrap();
            let s = api.store.lock().unwrap();
            let id = s.create_thread("Add the form", "claude", None).unwrap();
            s.set_session_pr(id, "https://github.com/harbor/site/pull/9").unwrap();
            s.set_session_pr_state(id, Some("open")).unwrap();
            id
        });
        vcx.update(|_, cx| nova.update(cx, |n, cx| {
            n.route = real_route(id, &Open::Pr);
            cx.notify();
        }));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("pane-tab-Pull request").is_some(), "the stored PR names the tab");
        for sel in ["pr-view", "pr-status", "pr-title", "pr-action-row", "pr-work", "pr-tabs", "pr-description"] {
            assert!(vcx.debug_bounds(sel).is_some(), "{sel} draws");
        }
        assert!(vcx.debug_bounds("pr-branches").is_none(), "a stored URL claims no branches it does not know");
    }
}
