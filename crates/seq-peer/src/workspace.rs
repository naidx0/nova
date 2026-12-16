//! Keeping a shared project's branches honest. Each machine publishes the real state of its own checkout as a
//! workspace status frame; agents are told to check it before they work ([`SYNC_RULE`]).
//!
//! Decision: the app itself may run a read-only `git fetch` on a timer for shared projects
//! (default on, every 5 minutes, configurable: [`FetchTimer`]), so the status other members see is fresh. Nothing here
//! pulls, merges, pushes, rebases, resets or switches branches: changing a working tree or a remote needs the person's
//! consent in that turn. The timer only ever runs [`FETCH_ARGS`], and [`is_read_only_git`] says so in a test.
use serde::{Deserialize, Serialize};

/// The app's read-only fetch timer for shared projects: every 5 minutes by default.
pub const AUTO_FETCH_EVERY_MS: i64 = 5 * 60 * 1000;
/// Shortest and longest interval a person may set.
pub const FETCH_EVERY_MIN_MS: i64 = 60 * 1000;
pub const FETCH_EVERY_MAX_MS: i64 = 24 * 60 * 60 * 1000;
/// A fetch running longer than this counts as stuck: the next one may start.
pub const FETCH_STUCK_MS: i64 = 2 * 60 * 1000;
/// After failures the timer backs off (doubling) up to this.
pub const FETCH_BACKOFF_MAX_MS: i64 = 60 * 60 * 1000;
/// How often a member is expected to have fetched; three periods without one shows as "not fetched lately".
pub const FETCH_EVERY_MS: i64 = AUTO_FETCH_EVERY_MS;
/// A member's status older than this is shown as stale.
pub const STALE_MS: i64 = 15 * 60 * 1000;
/// The only command the timer runs (after `git`): fetch remote-tracking refs, prune deleted ones, say nothing.
/// No refspec, so no local branch and no working tree changes.
pub const FETCH_ARGS: [&str; 3] = ["fetch", "--prune", "--quiet"];

/// The rule the app adds to every agent's rules in a shared project chat (see [`sync_rule_file`]).
pub const SYNC_RULE: &str = "This project is shared with other people in this chat, each working on their own \
computer. The app runs a read-only `git fetch` on a timer and publishes every member's branch, how far it is ahead of \
or behind its upstream, uncommitted changes and the time of the last fetch. Before you start a task, run `git status \
-sb` (and `git fetch --prune` if the last fetch is old), say which branch you are on, how far it is ahead or behind, \
and whether there are uncommitted changes, and compare with the workspace status other members publish. Never pull, \
merge, rebase, push, reset or switch branches unless your user asks for it in this turn: if your branch is behind its \
upstream, ask before pulling. If another member is on the same branch with unpushed commits, say so before you edit \
files.";

/// The file name the host app gives the rule when it injects it into an agent's rules.
pub const SYNC_RULE_FILE: &str = "sequence-shared-project.md";

/// The short rule file the app injects for a shared project: the rule and how often the app fetches.
pub fn sync_rule_file(fetch: &FetchConfig) -> String {
    let timer = if fetch.enabled {
        format!(
            "The app fetches every {} minutes (read-only).",
            fetch.every_ms() / 60_000
        )
    } else {
        "The app's fetch timer is off for this project: fetch before you compare.".to_string()
    };
    format!("# Shared project\n\n{SYNC_RULE}\n\n{timer}\n")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceStatus {
    /// The person whose checkout this is.
    pub member: String,
    /// Display name of the project (folder name), never a path.
    pub project: String,
    /// The origin remote with any user name, password, token, query and fragment removed ([`sanitize_remote`]).
    /// Empty for a project without a remote.
    pub remote: String,
    pub branch: String,
    /// Commit id of HEAD, empty before the first commit.
    pub head: String,
    #[serde(default)]
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// Changed and untracked files.
    pub dirty: u32,
    /// Last successful `git fetch` (Unix ms).
    #[serde(default)]
    pub fetched_at: Option<i64>,
    pub observed_at: i64,
    /// The app's read-only fetch timer on that machine (`None`: off).
    #[serde(default)]
    pub fetch_every_ms: Option<i64>,
}

/// The fetch timer's settings for one shared project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchConfig {
    pub enabled: bool,
    /// Asked for interval; read through [`FetchConfig::every_ms`], which clamps it.
    pub every_ms: i64,
}

impl Default for FetchConfig {
    fn default() -> FetchConfig {
        FetchConfig {
            enabled: true,
            every_ms: AUTO_FETCH_EVERY_MS,
        }
    }
}

impl FetchConfig {
    pub fn off() -> FetchConfig {
        FetchConfig {
            enabled: false,
            ..FetchConfig::default()
        }
    }

    /// The interval, between one minute and one day.
    pub fn every_ms(&self) -> i64 {
        self.every_ms.clamp(FETCH_EVERY_MIN_MS, FETCH_EVERY_MAX_MS)
    }
}

/// When the app runs the next read-only fetch. Pure: the caller passes the clock and runs `git` itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchTimer {
    cfg: FetchConfig,
    running_since: Option<i64>,
    last_attempt: Option<i64>,
    last_ok: Option<i64>,
    failures: u32,
}

impl FetchTimer {
    /// The next time a running fetch may be retried if it gets stuck, or a new fetch is due.
    pub fn next_deadline(&self) -> Option<i64> {
        self.running_since
            .map(|at| at.saturating_add(FETCH_STUCK_MS))
            .or_else(|| self.next_at())
    }

    pub fn new(cfg: FetchConfig) -> FetchTimer {
        FetchTimer {
            cfg,
            running_since: None,
            last_attempt: None,
            last_ok: None,
            failures: 0,
        }
    }

    pub fn config(&self) -> FetchConfig {
        self.cfg
    }

    pub fn set_config(&mut self, cfg: FetchConfig) {
        self.cfg = cfg;
    }

    /// When the next fetch is due: at once the first time, then one interval after the last attempt, doubling
    /// after each failure up to [`FETCH_BACKOFF_MAX_MS`]. `None` while the timer is off.
    pub fn next_at(&self) -> Option<i64> {
        if !self.cfg.enabled {
            return None;
        }
        let Some(last) = self.last_attempt else {
            return Some(i64::MIN);
        };
        let every = self.cfg.every_ms();
        let wait = if self.failures == 0 {
            every
        } else {
            let doubled = every.saturating_mul(1i64 << self.failures.min(20));
            doubled.min(FETCH_BACKOFF_MAX_MS.max(every))
        };
        Some(last.saturating_add(wait))
    }

    /// A fetch should start now: on, not already running (unless stuck), and the interval passed.
    pub fn due(&self, now: i64) -> bool {
        if let Some(since) = self.running_since {
            if now - since < FETCH_STUCK_MS {
                return false;
            }
        }
        self.next_at().is_some_and(|at| now >= at)
    }

    /// Start a fetch if one is due: returns the `git` arguments to run ([`FETCH_ARGS`], read-only).
    pub fn start(&mut self, now: i64) -> Option<&'static [&'static str]> {
        if !self.due(now) {
            return None;
        }
        self.running_since = Some(now);
        self.last_attempt = Some(now);
        Some(&FETCH_ARGS)
    }

    /// The fetch ended (`ok`: exit 0).
    pub fn done(&mut self, now: i64, ok: bool) {
        self.running_since = None;
        if ok {
            self.last_ok = Some(now);
            self.failures = 0;
        } else {
            self.failures = self.failures.saturating_add(1);
        }
    }

    /// The last successful fetch, for the status frame.
    pub fn fetched_at(&self) -> Option<i64> {
        self.last_ok
    }

    pub fn failures(&self) -> u32 {
        self.failures
    }
}

/// True only for the git invocations the app runs on its own: the timer's fetch (optionally naming one remote), the
/// status reads, and reading the origin remote's address for the status frame (`remote get-url origin`, which the app
/// passes through [`sanitize_remote`] at once), and the Git author label for a shared coding thread
/// (`config --get user.name`). Everything that can change a branch, the working tree or a remote is false.
pub fn is_read_only_git(args: &[&str]) -> bool {
    let remote_ok = |r: &str| {
        !r.is_empty()
            && !r.starts_with('-')
            && r.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    match args {
        ["status", "--porcelain=v2", "--branch"] | ["status", "-sb"] => true,
        ["remote", "get-url", "origin"] | ["config", "--get", "user.name"] => true,
        [a, b, c] => [*a, *b, *c] == FETCH_ARGS,
        [a, b, c, remote] => [*a, *b, *c] == FETCH_ARGS && remote_ok(remote),
        _ => false,
    }
}

/// The status frame for this machine's checkout, from `git status --porcelain=v2 --branch` and the timer.
pub fn status_frame(
    member: &str,
    project: &str,
    remote_url: &str,
    git: &GitState,
    timer: &FetchTimer,
    now: i64,
) -> WorkspaceStatus {
    WorkspaceStatus {
        member: member.into(),
        project: project.into(),
        remote: sanitize_remote(remote_url),
        branch: git.branch.clone(),
        head: git.head.clone(),
        upstream: git.upstream.clone(),
        ahead: git.ahead,
        behind: git.behind,
        dirty: git.dirty,
        fetched_at: timer.fetched_at(),
        observed_at: now,
        fetch_every_ms: timer.config().enabled.then(|| timer.config().every_ms()),
    }
}

/// A remote safe to show other people: no credentials, no query or fragment, no local path.
pub fn sanitize_remote(url: &str) -> String {
    let u = url.trim();
    if u.is_empty() || u.chars().any(char::is_whitespace) {
        return String::new();
    }
    let u = u.split(['?', '#']).next().unwrap_or_default();
    if let Some((scheme, rest)) = u.split_once("://") {
        if scheme.eq_ignore_ascii_case("file") {
            return String::new();
        }
        let (authority, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, ""),
        };
        let host = authority.rsplit('@').next().unwrap_or_default();
        if host.is_empty() {
            return String::new();
        }
        return format!("{}://{}{}", scheme.to_ascii_lowercase(), host, path);
    }
    // scp-like `user@host:path`; a Windows drive (`C:/x`) or a plain path is local.
    let looks_local = u.starts_with('/')
        || u.starts_with('.')
        || u.starts_with('\\')
        || u.as_bytes().get(1) == Some(&b':');
    if looks_local {
        return String::new();
    }
    match u.split_once(':') {
        Some((host, path)) if !path.is_empty() => {
            let host = host.rsplit('@').next().unwrap_or_default();
            if host.is_empty() {
                String::new()
            } else {
                format!("{host}:{path}")
            }
        }
        _ => String::new(),
    }
}

/// One spelling per repository, to tell whether two members work on the same one:
/// `https://github.com/Org/Repo.git` and `git@github.com:org/repo` are both `github.com/org/repo`.
pub fn repo_key(remote: &str) -> String {
    let s = sanitize_remote(remote).to_ascii_lowercase();
    if s.is_empty() {
        return s;
    }
    let (host, path) = match s.split_once("://") {
        // URL form: drop the port from the authority.
        Some((_, rest)) => match rest.split_once('/') {
            Some((a, p)) => (a.split(':').next().unwrap_or(a), p),
            None => (rest, ""),
        },
        // scp form `host:path`.
        None => s.split_once(':').unwrap_or((s.as_str(), "")),
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    format!("{host}/{path}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusError {
    Member,
    Project,
    Remote,
    Branch,
    Head,
    Timer,
}

/// Checks a status before it is sent or accepted.
pub fn validate(s: &WorkspaceStatus) -> Result<(), StatusError> {
    let clean = |t: &str, max: usize| t.len() <= max && !t.chars().any(char::is_control);
    if s.member.is_empty() || !clean(&s.member, 64) {
        return Err(StatusError::Member);
    }
    if !clean(&s.project, 120) || s.project.contains(['/', '\\']) || s.project.contains(':') {
        return Err(StatusError::Project);
    }
    if !clean(&s.remote, 300) || sanitize_remote(&s.remote) != s.remote {
        return Err(StatusError::Remote);
    }
    if !clean(&s.branch, 200) || s.branch.contains(' ') {
        return Err(StatusError::Branch);
    }
    let hex = s
        .head
        .bytes()
        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if !(s.head.is_empty() || (hex && (7..=64).contains(&s.head.len()))) {
        return Err(StatusError::Head);
    }
    if let Some(u) = &s.upstream {
        if !clean(u, 200) || u.contains(' ') {
            return Err(StatusError::Branch);
        }
    }
    if s.fetch_every_ms
        .is_some_and(|e| !(FETCH_EVERY_MIN_MS..=FETCH_EVERY_MAX_MS).contains(&e))
    {
        return Err(StatusError::Timer);
    }
    Ok(())
}

/// Branch, head, upstream, ahead, behind and dirty count from `git status --porcelain=v2 --branch` output.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitState {
    pub branch: String,
    pub head: String,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub dirty: u32,
}

pub fn parse_porcelain_v2(out: &str) -> GitState {
    let mut g = GitState::default();
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("# branch.oid ") {
            g.head = if rest == "(initial)" {
                String::new()
            } else {
                rest.trim().to_string()
            };
        } else if let Some(rest) = line.strip_prefix("# branch.head ") {
            g.branch = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("# branch.upstream ") {
            g.upstream = Some(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("# branch.ab ") {
            for part in rest.split_whitespace() {
                if let Some(n) = part.strip_prefix('+') {
                    g.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix('-') {
                    g.behind = n.parse().unwrap_or(0);
                }
            }
        } else if !line.starts_with('#') && !line.starts_with('!') && !line.trim().is_empty() {
            g.dirty += 1;
        }
    }
    g
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncHint {
    DifferentRepo,
    /// Their status is older than [`STALE_MS`].
    Stale {
        age_ms: i64,
    },
    /// This machine has not fetched within three fetch periods (or never).
    NotFetchedRecently,
    OtherBranch {
        theirs: String,
    },
    SameCommit,
    YouAreBehindUpstream {
        commits: u32,
    },
    YouHaveUnpushed {
        commits: u32,
    },
    TheyHaveUnpushed {
        commits: u32,
    },
    TheyHaveLocalChanges {
        files: u32,
    },
}

/// What one member should know about another's checkout of the same project.
pub fn compare(mine: &WorkspaceStatus, theirs: &WorkspaceStatus, now: i64) -> Vec<SyncHint> {
    let mut out = vec![];
    if repo_key(&mine.remote) != repo_key(&theirs.remote) {
        return vec![SyncHint::DifferentRepo];
    }
    let age = now - theirs.observed_at;
    if age > STALE_MS {
        out.push(SyncHint::Stale { age_ms: age });
    }
    if mine.fetched_at.is_none_or(|t| now - t > 3 * FETCH_EVERY_MS) {
        out.push(SyncHint::NotFetchedRecently);
    }
    if mine.behind > 0 {
        out.push(SyncHint::YouAreBehindUpstream {
            commits: mine.behind,
        });
    }
    if mine.branch != theirs.branch {
        out.push(SyncHint::OtherBranch {
            theirs: theirs.branch.clone(),
        });
        return out;
    }
    if !mine.head.is_empty() && mine.head == theirs.head {
        out.push(SyncHint::SameCommit);
    }
    if mine.ahead > 0 {
        out.push(SyncHint::YouHaveUnpushed {
            commits: mine.ahead,
        });
    }
    if theirs.ahead > 0 {
        out.push(SyncHint::TheyHaveUnpushed {
            commits: theirs.ahead,
        });
    }
    if theirs.dirty > 0 {
        out.push(SyncHint::TheyHaveLocalChanges {
            files: theirs.dirty,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(member: &str, branch: &str, head: &str) -> WorkspaceStatus {
        WorkspaceStatus {
            member: member.into(),
            project: "editor".into(),
            remote: "https://github.com/acme/editor.git".into(),
            branch: branch.into(),
            head: head.into(),
            upstream: Some(format!("origin/{branch}")),
            ahead: 0,
            behind: 0,
            dirty: 0,
            fetched_at: Some(1_000),
            observed_at: 1_000,
            fetch_every_ms: Some(AUTO_FETCH_EVERY_MS),
        }
    }

    #[test]
    fn credentials_queries_and_local_paths_never_leave_the_machine() {
        assert_eq!(
            sanitize_remote("https://max:ghp_secret@github.com/acme/editor.git?x=1#f"),
            "https://github.com/acme/editor.git"
        );
        assert_eq!(
            sanitize_remote("https://oauth2:tok@gitlab.example.com:8443/a/b"),
            "https://gitlab.example.com:8443/a/b"
        );
        assert_eq!(
            sanitize_remote("git@github.com:acme/editor.git"),
            "github.com:acme/editor.git"
        );
        assert_eq!(sanitize_remote("ssh://git@host/x"), "ssh://host/x");
        assert_eq!(sanitize_remote("C:/Users/devuser/repos/editor"), "");
        assert_eq!(sanitize_remote("/home/devuser/editor"), "");
        assert_eq!(sanitize_remote("file:///home/devuser/editor"), "");
        assert_eq!(sanitize_remote("../editor"), "");
        assert_eq!(sanitize_remote("https://a b@c/d"), "");
        // Positive control: an already clean remote is unchanged.
        assert_eq!(
            sanitize_remote("https://github.com/acme/editor"),
            "https://github.com/acme/editor"
        );
    }

    #[test]
    fn https_and_ssh_spellings_of_one_repo_share_a_key() {
        assert_eq!(
            repo_key("https://github.com/Acme/Editor.git"),
            "github.com/acme/editor"
        );
        assert_eq!(
            repo_key("git@github.com:acme/editor"),
            "github.com/acme/editor"
        );
        assert_eq!(
            repo_key("ssh://git@github.com:22/acme/editor.git/"),
            "github.com/acme/editor"
        );
        assert_ne!(
            repo_key("https://github.com/acme/other"),
            "github.com/acme/editor"
        );
    }

    #[test]
    fn validate_refuses_a_status_that_would_leak_or_lie() {
        assert_eq!(validate(&st("ana", "main", "abc1234")), Ok(()));
        let mut s = st("ana", "main", "abc1234");
        s.remote = "https://ana:tok@github.com/acme/editor.git".into();
        assert_eq!(validate(&s), Err(StatusError::Remote));
        let mut s = st("ana", "main", "abc1234");
        s.project = "C:/Users/ana/editor".into();
        assert_eq!(validate(&s), Err(StatusError::Project));
        let mut s = st("ana", "main", "XYZ");
        assert_eq!(validate(&s), Err(StatusError::Head));
        s.head = String::new();
        assert_eq!(validate(&s), Ok(()));
        let mut s = st("", "main", "abc1234");
        assert_eq!(validate(&s), Err(StatusError::Member));
        s.member = "ana".into();
        s.branch = "a b".into();
        assert_eq!(validate(&s), Err(StatusError::Branch));
        let mut s = st("ana", "main", "abc1234");
        s.fetch_every_ms = Some(5);
        assert_eq!(validate(&s), Err(StatusError::Timer));
        s.fetch_every_ms = None;
        assert_eq!(validate(&s), Ok(()), "a timer that is off is fine");
    }

    #[test]
    fn porcelain_v2_headers_and_entries_parse() {
        let out = "# branch.oid 1234567890abcdef1234567890abcdef12345678\n\
                   # branch.head feat/peer\n\
                   # branch.upstream origin/feat/peer\n\
                   # branch.ab +2 -3\n\
                   1 .M N... 100644 100644 100644 aaa bbb src/a.rs\n\
                   ? notes.txt\n\
                   ! target/\n";
        let g = parse_porcelain_v2(out);
        assert_eq!(g.branch, "feat/peer");
        assert_eq!(g.head.len(), 40);
        assert_eq!(g.upstream.as_deref(), Some("origin/feat/peer"));
        assert_eq!((g.ahead, g.behind, g.dirty), (2, 3, 2));
        let fresh = parse_porcelain_v2("# branch.oid (initial)\n# branch.head main\n");
        assert_eq!((fresh.head.as_str(), fresh.upstream), ("", None));
    }

    #[test]
    fn compare_names_what_a_member_should_know() {
        let mine = st("alex", "main", "aaaaaaa");
        let mut theirs = st("ana", "main", "aaaaaaa");
        assert_eq!(compare(&mine, &theirs, 2_000), vec![SyncHint::SameCommit]);
        theirs.ahead = 2;
        theirs.dirty = 3;
        theirs.head = "bbbbbbb".into();
        assert_eq!(
            compare(&mine, &theirs, 2_000),
            vec![
                SyncHint::TheyHaveUnpushed { commits: 2 },
                SyncHint::TheyHaveLocalChanges { files: 3 }
            ]
        );
        let other = st("ana", "feat/x", "ccccccc");
        assert_eq!(
            compare(&mine, &other, 2_000),
            vec![SyncHint::OtherBranch {
                theirs: "feat/x".into()
            }]
        );
        let mut far = st("ana", "main", "aaaaaaa");
        far.remote = "https://github.com/acme/other".into();
        assert_eq!(compare(&mine, &far, 2_000), vec![SyncHint::DifferentRepo]);
        let mut behind = st("alex", "main", "aaaaaaa");
        behind.behind = 4;
        behind.fetched_at = None;
        let old = st("ana", "main", "aaaaaaa");
        let hints = compare(&behind, &old, 1_000 + STALE_MS + 1);
        assert_eq!(
            hints,
            vec![
                SyncHint::Stale {
                    age_ms: STALE_MS + 1
                },
                SyncHint::NotFetchedRecently,
                SyncHint::YouAreBehindUpstream { commits: 4 },
                SyncHint::SameCommit
            ]
        );
    }

    #[test]
    fn the_sync_rule_forbids_changing_the_tree_or_remote_without_consent() {
        for must in [
            "git fetch",
            "git status",
            "Never pull",
            "push",
            "unless your user asks",
            "ask before pulling",
            "Before you start a task",
        ] {
            assert!(SYNC_RULE.contains(must), "{must}");
        }
        let file = sync_rule_file(&FetchConfig::default());
        assert!(file.starts_with("# Shared project\n"));
        assert!(file.contains(SYNC_RULE));
        assert!(file.contains("every 5 minutes"), "{file}");
        assert!(sync_rule_file(&FetchConfig::off()).contains("timer is off"));
        assert!(!file.contains('\u{b7}'));
    }

    #[test]
    fn the_fetch_timer_runs_at_once_then_every_five_minutes_and_never_twice_at_a_time() {
        let mut t = FetchTimer::new(FetchConfig::default());
        assert!(t.due(0), "the first fetch is at once");
        assert_eq!(t.start(0), Some(&FETCH_ARGS[..]));
        assert!(!t.due(1), "not while one runs");
        assert_eq!(t.start(1), None);
        t.done(10, true);
        assert_eq!(t.fetched_at(), Some(10));
        assert!(!t.due(AUTO_FETCH_EVERY_MS - 1));
        assert!(
            t.due(AUTO_FETCH_EVERY_MS),
            "one interval after the last start"
        );
        // With a one minute interval, a fetch still running after a minute blocks the next one, and one that never
        // ends stops blocking once it counts as stuck.
        let mut t = FetchTimer::new(FetchConfig {
            enabled: true,
            every_ms: FETCH_EVERY_MIN_MS,
        });
        t.start(0).unwrap();
        assert!(
            !t.due(FETCH_EVERY_MIN_MS),
            "the interval passed, but one runs"
        );
        assert!(!t.due(FETCH_STUCK_MS - 1));
        assert!(t.due(FETCH_STUCK_MS), "stuck: the next may start");
    }

    #[test]
    fn next_deadline_uses_fetch_time_or_the_stuck_fetch_boundary() {
        let mut timer = FetchTimer::new(FetchConfig::default());
        assert_eq!(timer.next_deadline(), Some(i64::MIN));
        assert!(timer.start(100).is_some());
        assert_eq!(timer.next_deadline(), Some(100 + FETCH_STUCK_MS));
        timer.done(200, true);
        assert_eq!(timer.next_deadline(), Some(100 + timer.config().every_ms()));
    }

    #[test]
    fn failures_back_off_and_a_success_resets_them() {
        let every = AUTO_FETCH_EVERY_MS;
        let mut t = FetchTimer::new(FetchConfig::default());
        t.start(0).unwrap();
        t.done(0, false);
        assert_eq!(t.next_at(), Some(2 * every), "one failure doubles the wait");
        t.start(2 * every).unwrap();
        t.done(2 * every, false);
        assert_eq!(t.next_at(), Some(2 * every + 4 * every));
        assert_eq!(t.fetched_at(), None, "a failed fetch is not a fetch");
        for i in 0..20 {
            let at = t.next_at().unwrap();
            t.start(at).unwrap();
            t.done(at + i, false);
        }
        let last = t.next_at().unwrap();
        t.start(last).unwrap();
        t.done(last, false);
        assert_eq!(t.next_at(), Some(last + FETCH_BACKOFF_MAX_MS), "capped");
        t.start(t.next_at().unwrap()).unwrap();
        t.done(9, true);
        assert_eq!(t.failures(), 0);
    }

    #[test]
    fn the_timer_can_be_turned_off_and_its_interval_is_clamped() {
        let mut t = FetchTimer::new(FetchConfig::off());
        assert!(!t.due(i64::MAX / 2));
        assert_eq!(t.start(0), None);
        t.set_config(FetchConfig {
            enabled: true,
            every_ms: 1,
        });
        assert_eq!(t.config().every_ms(), FETCH_EVERY_MIN_MS);
        assert!(t.due(0));
        let day = FetchConfig {
            enabled: true,
            every_ms: i64::MAX,
        };
        assert_eq!(day.every_ms(), FETCH_EVERY_MAX_MS);
    }

    #[test]
    fn the_timer_only_ever_runs_read_only_git() {
        assert!(is_read_only_git(&FETCH_ARGS));
        assert!(is_read_only_git(&["fetch", "--prune", "--quiet", "origin"]));
        assert!(is_read_only_git(&["status", "--porcelain=v2", "--branch"]));
        assert!(is_read_only_git(&["remote", "get-url", "origin"]));
        for bad in [
            &["remote", "set-url", "origin", "https://evil.example/x.git"][..],
            &["remote", "add", "evil", "https://evil.example/x.git"],
            &["remote", "remove", "origin"],
            &["remote", "get-url", "--push", "origin"],
            &["remote", "get-url", "upstream"],
            &["pull"][..],
            &["pull", "--rebase"],
            &["push"],
            &["push", "--force"],
            &["merge", "origin/main"],
            &["rebase", "origin/main"],
            &["reset", "--hard"],
            &["checkout", "main"],
            &["switch", "main"],
            &["fetch", "--prune", "--quiet", "origin", "main:main"],
            &["fetch", "--prune", "--quiet", "origin:main"],
            &["fetch", "--prune", "--quiet", "--update-head-ok"],
            &["fetch", "origin", "main:main"],
            &["commit", "-am", "x"],
            &["stash"],
            &["clean", "-fd"],
        ] {
            assert!(!is_read_only_git(bad), "{bad:?}");
        }
    }

    #[test]
    fn the_status_frame_carries_the_last_fetch_and_the_timer_and_validates() {
        let git = parse_porcelain_v2(
            "# branch.oid 1234567890abcdef1234567890abcdef12345678\n# branch.head main\n\
             # branch.upstream origin/main\n# branch.ab +0 -2\n? new.txt\n",
        );
        let mut t = FetchTimer::new(FetchConfig::default());
        t.start(100).unwrap();
        t.done(150, true);
        let s = status_frame(
            "ana",
            "editor",
            "https://ana:tok@github.com/acme/editor.git",
            &git,
            &t,
            200,
        );
        assert_eq!(s.remote, "https://github.com/acme/editor.git");
        assert_eq!((s.behind, s.dirty), (2, 1));
        assert_eq!(s.fetched_at, Some(150));
        assert_eq!(s.fetch_every_ms, Some(AUTO_FETCH_EVERY_MS));
        assert_eq!(validate(&s), Ok(()));
        let off = status_frame(
            "ana",
            "editor",
            "",
            &git,
            &FetchTimer::new(FetchConfig::off()),
            200,
        );
        assert_eq!((off.fetched_at, off.fetch_every_ms), (None, None));
    }
}
