//! The walk-away run: give the harness a brief (an MD file's text) and a project folder, leave, come back to one report.
//! The brief goes to one agent session as it is, plus the folder; there is no rules text, the agent decides how to work
//! (it has the harness tools and the turn guard keeps its turn open while delegated tasks run). A caller that wants nobody-home
//! safety sets the run held (`set_run_held`), so a question nobody answers is denied after the hold instead of blocking.
use crate::failover::{drive, Host};
use crate::{AgentEvent, Session};
use std::path::Path;
use std::time::Instant;
use tokio::sync::{mpsc, oneshot};

/// What a brief run came to.
#[derive(Debug, Clone)]
pub struct BriefOutcome {
    /// The agent's final reply text.
    pub reply: String,
    /// Stopped before it finished (Stop, or a session that ended with an error code).
    pub stopped: bool,
    /// How many events the run produced.
    pub events: usize,
    pub seconds: u64,
}

/// The prompt a brief run sends: the brief as written, then the folder it works in, [`CHECK_WHOLE_TASK`] and
/// [`VERIFY_BEFORE_DONE`], then [`APP_RULE`] when the brief asks for an app. Empty briefs are refused.
pub fn brief_prompt(brief: &str, project: &Path) -> Result<String, String> {
    let brief = brief.trim();
    if brief.is_empty() {
        return Err("The brief is empty.".into());
    }
    let prompt = format!(
        "{brief}\n\nWork in {}. {CHECK_WHOLE_TASK} {VERIFY_BEFORE_DONE} When you are done, say in a few sentences what you \
         did and what is left.",
        project.display()
    );
    Ok(with_app_rule(prompt, brief))
}

/// [`brief_prompt`] plus a profile's skill loadout: the SKILL.md text of each named skill and no other, or names and paths
/// only when the texts together pass `MAX_READ`. No names is [`brief_prompt`] as it was; a name that matches no skill is
/// left out.
pub fn brief_prompt_with_skills(
    brief: &str,
    project: &Path,
    skills: &[String],
    home: Option<&Path>,
) -> Result<String, String> {
    let prompt = brief_prompt(brief, project)?;
    if skills.is_empty() {
        return Ok(prompt);
    }
    let found = sequence_core::skills::list_skills(Some(project), home);
    let mut items: Vec<(String, String, Option<String>)> = vec![];
    for want in skills {
        let hit = found.iter().find(|s| s.name == *want || s.dir == *want);
        if let Some(s) = hit {
            let base = if s.scope == "project" {
                Some(project)
            } else {
                home
            };
            let path = base.map(|b| {
                b.join(".claude")
                    .join("skills")
                    .join(&s.dir)
                    .join("SKILL.md")
            });
            let shown = path
                .as_ref()
                .map_or(String::new(), |p| p.display().to_string());
            // Read again only through the hardened, capped open (#907): a swap since the listing is never sent. One byte
            // past the cap, so a text over it still puts the loadout over and every skill is sent by path.
            let max = sequence_core::skills::MAX_READ + 1;
            let text = path.and_then(|p| sequence_core::skills::read_skill(&p, max));
            items.push((s.name.clone(), shown, text));
        } else if let Some(t) = sequence_core::skills::builtin_text(want) {
            items.push((want.clone(), "built in".into(), Some(t.to_string())));
        }
    }
    let total: usize = items
        .iter()
        .map(|i| i.2.as_ref().map_or(0, String::len))
        .sum();
    let inline = total as u64 <= sequence_core::skills::MAX_READ;
    let mut out = format!("{prompt}\n\nSkills for this task:");
    for (name, path, text) in items {
        match text.filter(|_| inline) {
            Some(t) => out.push_str(&format!("\n\n## {name}\n{}", t.trim())),
            None => out.push_str(&format!("\n- {name}: {path}")),
        }
    }
    Ok(out)
}

/// Run `brief` on `session` (an `agent` session) in `project` to the end of its turn.
pub async fn run_brief(
    host: &dyn Host,
    session: Box<dyn Session>,
    agent: &str,
    brief: &str,
    project: &Path,
) -> Result<BriefOutcome, String> {
    let prompt = brief_prompt(brief, project)?;
    Ok(run_prompt(host, session, agent, &prompt).await)
}

/// Run a finished prompt on `session` to the end of its turn.
pub async fn run_prompt(
    host: &dyn Host,
    session: Box<dyn Session>,
    agent: &str,
    prompt: &str,
) -> BriefOutcome {
    let started = Instant::now();
    let (tx, mut rx) = mpsc::channel::<AgentEvent>(256);
    let (_stop_tx, mut stop_rx) = oneshot::channel::<()>();
    let run = async {
        let reply = drive(host, session, agent, prompt, None, &tx, &mut stop_rx).await;
        drop(tx);
        reply
    };
    let collect = async {
        let (mut events, mut stopped) = (0usize, false);
        while let Some(e) = rx.recv().await {
            events += 1;
            if let AgentEvent::Exit {
                code, termination, ..
            } = &e
            {
                stopped = *termination == Some(crate::ExitTermination::Stopped)
                    || (termination.is_none() && code.is_some_and(|c| c != 0));
            }
        }
        (events, stopped)
    };
    let (reply, (events, stopped)) = tokio::join!(run, collect);
    BriefOutcome {
        reply,
        stopped,
        events,
        seconds: started.elapsed().as_secs(),
    }
}

/// The one report a walk-away run leaves, as Markdown.
pub fn report_md(agent: &str, project: &Path, out: &BriefOutcome) -> String {
    format!(
        "# Brief report\n\nAgent: {agent}\nProject: {}\nResult: {}\nTime: {}s, {} events\n\n## What the agent said\n\n{}\n",
        project.display(),
        if out.stopped { "stopped before it finished" } else { "finished" },
        out.seconds,
        out.events,
        out.reply.trim()
    )
}

/// The prompt for a brief given by path: short however long the brief is (a whole plan or document does not travel as one
/// argument or one message), and it tells the agent nobody can answer until it is done.
pub fn brief_prompt_for_path(brief: &Path, project: &Path) -> String {
    format!(
        "Your brief is at {}. Read it first, and read it again before you finish. Work in {}. {CHECK_WHOLE_TASK} \
         {VERIFY_BEFORE_DONE} {NOBODY_HOME}",
        brief.display(),
        project.display()
    )
}

/// One line of direction every walk-away prompt carries right after the task (inline, by path, and `run_brief`'s): check
/// the change against the whole stated contract, not only the part the task names. On raw Claude Haiku over the 12-task
/// hard set, 2 repeats, this sentence after the task took completion from 22/24 to 24/24 for 18% more cost
/// (docs/archive/LOG-2026-10-29-day.md, "One line of direction"); the owner allows that trade. A walk-away run only: chat turns
/// do not carry it, since every request there pays for its preamble (`crates/seq-mcp/tests/harness.rs` budgets).
pub const CHECK_WHOLE_TASK: &str = "Before you finish, check your change against everything the README and the tests say this code must do, not only the task named above.";

/// Rule 1 of docs/research/RESEARCH-ability-vs-cost-2026-10-30.md, verify before you stop: every walk-away prompt carries
/// this sentence right after [`CHECK_WHOLE_TASK`], so the run does not end on an unchecked last edit and its reply names
/// what was not verified (docs/archive/LOG-2026-10-29-day.md, "Verify before stopping"). A walk-away run only, like the line
/// before it: chat turns do not carry it.
pub const VERIFY_BEFORE_DONE: &str = "Do not finish until you have re-read the request and run the checks (tests, build) on your last change; in your final message, list what you did not verify.";

/// What every walk-away prompt ends with: nobody can answer, and what to say at the end.
const NOBODY_HOME: &str =
    "Nobody can answer questions until you are done: decide, note your assumptions, and carry on. \
                           When you finish, say in a few sentences what you did and what is left.";

/// The largest brief (its text, trimmed, in bytes) that travels in the prompt itself ([`brief_prompt_for_file`]).
pub const INLINE_BRIEF_MAX: usize = 4 * 1024;

/// The prompt for a brief file whose text is `text`. A brief of at most [`INLINE_BRIEF_MAX`] bytes travels in the prompt,
/// after the path it came from, so the agent spends no model call reading it and none reading it again (the bench of Oct
/// 29 2026, docs/reviews/bench-2026-10-29.md). A longer one travels by path ([`brief_prompt_for_path`]). Either way a
/// brief that asks for an app ends with [`APP_RULE`].
pub fn brief_prompt_for_file(text: &str, brief: &Path, project: &Path) -> String {
    let text = text.trim();
    let prompt = if text.len() > INLINE_BRIEF_MAX {
        brief_prompt_for_path(brief, project)
    } else {
        format!(
            "Your brief (from {}):\n\n{text}\n\nWork in {}. {CHECK_WHOLE_TASK} {VERIFY_BEFORE_DONE} {NOBODY_HOME}",
            brief.display(),
            project.display()
        )
    };
    with_app_rule(prompt, text)
}

/// The app contract (docs/repo-to-app-plan.md, slice 2): what a run that makes an app leaves behind, for the person and
/// for Nova. It goes only with a request that asks for an app ([`asks_for_app`]), as the prompt's last paragraph, so no
/// other brief and none of the harness's per-request lists pay for it; at most 80 tokens. APP.md's `Start:` and `Port:`
/// lines are what the bench check reads (`scripts/bench-tasks-app/app-md.mjs`); the `App:` line is what [`app_url`] reads.
pub const APP_RULE: &str = "If this makes an app: write APP.md with Start: `<exact command>`, Port: <n> and Try: <one thing to do>; start it in the background and check the port answers; stop it before you finish unless asked to keep it running; end your reply with the line App: http://localhost:<n>/";

/// Whether a brief or a chat request asks for an app: a new app, site, page or interface, named with "a", "an" or "new" at
/// most six words before it ("into a simple, phone-friendly web app"). One about an app that exists ("the app", "my app",
/// "a bug in the app") is not: "the", a possessive or a preposition in between ends the look back. A false match costs
/// [`APP_RULE`]'s few tokens once, and the rule only applies when the work makes an app.
pub fn asks_for_app(text: &str) -> bool {
    let words: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    (0..words.len()).any(|i| {
        let before = i.checked_sub(1).map(|p| words[p].as_str());
        // Where the name starts: one word ("app", "website") or two ("web page", "front end", "user interface").
        let start = match (before, words[i].as_str()) {
            (
                _,
                "app" | "apps" | "webapp" | "website" | "webpage" | "dashboard" | "frontend" | "ui"
                | "gui" | "pwa",
            ) => i,
            (Some("web"), "page" | "site")
            | (Some("front"), "end")
            | (Some("user"), "interface") => i - 1,
            _ => return false,
        };
        words[start.saturating_sub(6)..start]
            .iter()
            .rev()
            .find_map(|w| match w.as_str() {
                "a" | "an" | "new" => Some(true),
                "the" | "this" | "that" | "my" | "our" | "your" | "its" | "their" | "his"
                | "her" | "in" | "of" | "on" | "for" | "to" | "with" | "from" | "at" | "by" => {
                    Some(false)
                }
                _ => None,
            })
            .unwrap_or(false)
    })
}

/// `prompt` with [`APP_RULE`] as its last paragraph when `brief` (a brief, or a chat message as the person wrote it) asks for
/// an app; any other prompt as it was. The app's chat turns use it too (`live::chat_turn_prompt`).
pub fn with_app_rule(prompt: String, brief: &str) -> String {
    if asks_for_app(brief) {
        format!("{prompt}\n\n{APP_RULE}")
    } else {
        prompt
    }
}

/// The local URL a run's reply reports on the app rule's `App:` line ([`APP_RULE`]), for the preview pane and the report's
/// `app_url`; the last such line wins. Lenient on the Markdown around it (a list or quote mark, bold, inline code, angle
/// brackets, a link), strict on where it points: http or https on this machine only (`localhost`, `127.0.0.1`, `[::1]`;
/// `0.0.0.0`, which browsers refuse, becomes `127.0.0.1`), with a port from 1 to 65535 when one is given. Anything else is
/// `None`, so a reply can never point Nova at another host. The URL comes back with a path (`/` at least).
pub fn app_url(reply: &str) -> Option<String> {
    reply.lines().rev().find_map(app_line_url)
}

/// The URL of one `App: <url>` line, see [`app_url`].
fn app_line_url(line: &str) -> Option<String> {
    let line = line.trim_start_matches(|c: char| {
        c.is_whitespace() || matches!(c, '>' | '-' | '+' | '*' | '_' | '#' | '`')
    });
    if !line.get(..3)?.eq_ignore_ascii_case("app") {
        return None;
    }
    let value = line[3..]
        .trim_start_matches(['*', '_'])
        .strip_prefix(':')?
        .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '*' | '_' | '`' | '<'));
    // A Markdown link opens its target: `[text](url)`.
    let value = match value.strip_prefix('[') {
        Some(link) => link.split_once("](")?.1,
        None => value,
    };
    let end = value
        .find(|c: char| c.is_whitespace() || matches!(c, '>' | ')' | '`' | '"' | '\'' | '<'))
        .unwrap_or(value.len());
    // Sentence ends and bold come off the end; a colon stays, so a template (`localhost:<n>`) keeps its empty port.
    let url = value[..end].trim_end_matches(['.', ',', ';', '!', '?', '*', '_']);
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let (authority, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let (host, port) = match authority.rsplit_once(':') {
        // `[::1]` has colons of its own: a port only follows its closing bracket.
        Some((host, port)) if !port.contains(']') => (host, Some(port)),
        _ => (authority, None),
    };
    let host = match host.to_ascii_lowercase().as_str() {
        h @ ("localhost" | "127.0.0.1" | "[::1]") => h.to_string(),
        "0.0.0.0" => "127.0.0.1".to_string(),
        _ => return None,
    };
    let port = match port {
        Some(p) if p.bytes().all(|b| b.is_ascii_digit()) => {
            format!(":{}", p.parse::<u16>().ok().filter(|n| *n > 0)?)
        }
        Some(_) => return None,
        None => String::new(),
    };
    let slash = if path.starts_with('/') { "" } else { "/" };
    Some(format!("{scheme}://{host}{port}{slash}{path}"))
}

/// What the run cost, from the CLI's own logs of this run's sessions only (its lead and the helpers that ran in the same
/// folder). The price is the API equivalent of those tokens; a model the price list does not know leaves it `None`
/// (reported as unpriced, never $0).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BriefTokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// Model calls counted.
    pub requests: usize,
    /// Calls on a model with no price; when not zero, `usd` is `None`.
    pub unpriced: usize,
    pub usd: Option<f64>,
}

impl BriefTokens {
    /// One line for the text report: the four counts, or that the logs held nothing of this run.
    pub fn tokens_line(&self) -> String {
        if self.requests == 0 {
            return "Tokens: none found in the CLI's logs".into();
        }
        format!(
            "Tokens: {} in, {} out, {} cache read, {} cache write ({} request{})",
            self.input,
            self.output,
            self.cache_read,
            self.cache_write,
            self.requests,
            if self.requests == 1 { "" } else { "s" }
        )
    }

    /// One line for the text report: the API-equivalent price, or why there is none.
    pub fn price_line(&self) -> String {
        match (self.usd, self.unpriced) {
            (Some(usd), _) => format!("Price: ${usd:.4} (API equivalent)"),
            (None, 0) => "Price: none (no usage counted)".into(),
            (None, n) => format!(
                "Price: unpriced ({n} request{} on a model with no price)",
                if n == 1 { "" } else { "s" }
            ),
        }
    }
}

/// What a walk-away run came to, for its one report.
#[derive(Debug, Clone)]
pub struct BriefReport {
    pub agent: String,
    pub project: String,
    pub outcome: crate::failover::Outcome,
    pub reply: String,
    pub seconds: u64,
    pub events: usize,
    /// Helpers the lead started: how many ended done and how many did not.
    pub sub_done: usize,
    pub sub_failed: usize,
    /// Questions nobody answered (denied after the hold): what the agent wanted to do.
    pub unanswered: Vec<String>,
    /// Tokens and price of this run's sessions.
    pub tokens: BriefTokens,
    /// MCP servers the agent used that Nova did not give it (its own account's connectors), by name, and whether one
    /// waited for the person to sign in ([`crate::acp::step_server`]).
    pub own_servers: Vec<(String, bool)>,
}

fn outcome_words(outcome: &crate::failover::Outcome) -> (&'static str, String) {
    use crate::failover::Outcome;
    match outcome {
        Outcome::Finished => ("finished", "finished".to_string()),
        Outcome::Failed(m) => ("failed", format!("failed: {m}")),
        Outcome::Limit(m) => ("limit", format!("stopped by a usage limit: {m}")),
        Outcome::Stopped => ("stopped", "stopped before it finished".to_string()),
    }
}

/// The report as JSON, for a caller that reads it by machine (the bench runner). `tokens.usd` is null when unpriced;
/// `app_url` is the reply's App line ([`app_url`]), null when it has none.
pub fn report_json(r: &BriefReport) -> serde_json::Value {
    let (status, detail) = outcome_words(&r.outcome);
    serde_json::json!({
        "agent": r.agent,
        "project": r.project,
        "outcome": status,
        "outcome_detail": detail,
        "reply": r.reply.trim(),
        "app_url": app_url(&r.reply),
        "seconds": r.seconds,
        "events": r.events,
        "sub_done": r.sub_done,
        "sub_failed": r.sub_failed,
        "unanswered": r.unanswered,
        "own_servers": r.own_servers.iter().map(|(name, waited)| serde_json::json!({"name": name, "waited_sign_in": waited})).collect::<Vec<_>>(),
        "tokens": {
            "input": r.tokens.input,
            "output": r.tokens.output,
            "cache_read": r.tokens.cache_read,
            "cache_write": r.tokens.cache_write,
            "requests": r.tokens.requests,
            "unpriced": r.tokens.unpriced,
            "usd": r.tokens.usd,
        },
    })
}

pub fn report(r: &BriefReport) -> String {
    let (_, result) = outcome_words(&r.outcome);
    let mut md = format!(
        "# Brief report\n\nAgent: {}\nProject: {}\nOutcome: {}\nSub-agents: {} done, {} not done\nTime: {}s, {} events\n{}\n{}\n",
        r.agent,
        r.project,
        result,
        r.sub_done,
        r.sub_failed,
        r.seconds,
        r.events,
        r.tokens.tokens_line(),
        r.tokens.price_line()
    );
    if r.unanswered.is_empty() {
        md.push_str("Needs you: nothing\n");
    } else {
        md.push_str(&format!(
            "Needs you: {} question(s), nobody answered, so they were not run\n",
            r.unanswered.len()
        ));
        for q in &r.unanswered {
            md.push_str(&format!("- {q}\n"));
        }
    }
    if !r.own_servers.is_empty() {
        let named: Vec<String> = r
            .own_servers
            .iter()
            .map(|(name, waited)| match waited {
                true => format!("{name} (waited for a sign-in)"),
                false => name.clone(),
            })
            .collect();
        md.push_str(&format!(
            "Its own connectors (not Nova's): {}\n",
            named.join(", ")
        ));
    }
    md.push_str(&format!("\n## What the agent said\n\n{}\n", r.reply.trim()));
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #907: a listed skill's SKILL.md swapped for a symlink or a hard link to the credential file between the listing and
    /// the read never puts the credential file in the prompt. A temp home, never the real one.
    #[cfg(unix)]
    #[test]
    fn a_skill_md_swapped_for_a_credential_link_never_reaches_the_brief() {
        let d = std::env::temp_dir().join(format!("seq-907-brief-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (home, project) = (d.join("home"), d.join("proj"));
        // A file the hardened open refuses as a credential file: the agent's own settings (its `env` may set a key).
        let (cred, dir) = (
            home.join(".claude/settings.json"),
            home.join(".claude/skills/x"),
        );
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(&cred, "{\"token\":\"CRED-SENTINEL\"}").unwrap();
        let (at, tmp, link) = (dir.join("SKILL.md"), dir.join(".plain"), dir.join(".link"));
        let real = "---\nname: x\ndescription: X.\n---\nUse tabs.";
        std::fs::write(&at, real).unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let leaks = std::thread::scope(|s| {
            s.spawn(|| {
                for i in 0.. {
                    if stop.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                    match i % 2 {
                        0 => std::os::unix::fs::symlink(&cred, &link).unwrap(),
                        _ => std::fs::hard_link(&cred, &link).unwrap(),
                    }
                    std::fs::rename(&link, &at).unwrap();
                    std::fs::write(&tmp, real).unwrap();
                    std::fs::rename(&tmp, &at).unwrap();
                }
            });
            let x = ["x".to_string()];
            let n = (0..500)
                .filter(|_| {
                    brief_prompt_with_skills("Go.", &project, &x, Some(&home))
                        .unwrap()
                        .contains("CRED-SENTINEL")
                })
                .count();
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            n
        });
        assert_eq!(leaks, 0, "the credential file never reaches the prompt");
        let p = brief_prompt_with_skills("Go.", &project, &["x".into()], Some(&home)).unwrap();
        assert!(
            p.contains("Use tabs."),
            "a real skill is still inlined: {p}"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_brief_of_at_most_4_kb_is_sent_in_the_prompt_and_a_longer_one_by_path() {
        let (file, project) = (Path::new("/briefs/goal.md"), Path::new("/work/site"));
        let head = "# Goal\nFix the footer.\n";
        let at_limit = format!("{head}{}", "z".repeat(INLINE_BRIEF_MAX - head.len()));
        // Surrounding blank lines are not the brief's, and do not count toward the limit.
        let p = brief_prompt_for_file(&format!("\n{at_limit}\n\n"), file, project);
        assert_eq!(
            p,
            format!(
                "Your brief (from {}):\n\n{at_limit}\n\nWork in {}. Before you finish, check your change against \
                 everything the README and the tests say this code must do, not only the task named above. Do not finish \
                 until you have re-read the request and run the checks (tests, build) on your last change; in your final \
                 message, list what you did not verify. Nobody can answer questions until you are done: decide, note your \
                 assumptions, and carry on. When you finish, say in a few sentences what you did and what is left.",
                file.display(),
                project.display()
            )
        );
        assert!(!p.contains("read it again"), "{p}");
        let over = format!("{at_limit}z");
        assert_eq!(
            brief_prompt_for_file(&over, file, project),
            brief_prompt_for_path(file, project)
        );
        // The path prompt is the one long briefs have always had, with the line that checks the whole task.
        assert_eq!(
            brief_prompt_for_path(file, project),
            format!(
                "Your brief is at {}. Read it first, and read it again before you finish. Work in {}. Before you finish, \
                 check your change against everything the README and the tests say this code must do, not only the task \
                 named above. Do not finish until you have re-read the request and run the checks (tests, build) on your \
                 last change; in your final message, list what you did not verify. Nobody can answer questions until you \
                 are done: decide, note your assumptions, and carry on. When you finish, say in a few sentences what you \
                 did and what is left.",
                file.display(),
                project.display()
            )
        );
    }

    /// Slice 2 of docs/repo-to-app-plan.md: a brief that asks for an app carries the app rule once, as its own paragraph
    /// after what every walk-away prompt says, inline or by path, and `run_brief`'s prompt too. Any other brief is byte for
    /// byte what it was, so only an app run pays for the rule (the per-request harness lists in
    /// `crates/seq-mcp/tests/harness.rs` do not carry it at all).
    #[test]
    fn an_app_brief_carries_the_app_rule_and_any_other_brief_is_unchanged() {
        let (file, project) = (Path::new("/briefs/app.md"), Path::new("/work/roman"));
        let app = "Turn this repository into an app I can use on my phone. Do not ask me anything.";
        assert_eq!(
            brief_prompt_for_file(&format!("\n{app}\n"), file, project),
            format!(
                "Your brief (from {}):\n\n{app}\n\nWork in {}. {CHECK_WHOLE_TASK} {VERIFY_BEFORE_DONE} {NOBODY_HOME}\n\n\
                 {APP_RULE}",
                file.display(),
                project.display()
            )
        );
        // A long brief travels by path; the rule still comes with it, read from the brief's text.
        let long = format!("{app}\n{}", "z".repeat(INLINE_BRIEF_MAX));
        assert_eq!(
            brief_prompt_for_file(&long, file, project),
            format!("{}\n\n{APP_RULE}", brief_prompt_for_path(file, project))
        );
        assert_eq!(
            brief_prompt(app, project).unwrap(),
            format!(
                "{app}\n\nWork in {}. {CHECK_WHOLE_TASK} {VERIFY_BEFORE_DONE} When you are done, say in a few sentences \
                 what you did and what is left.\n\n{APP_RULE}",
                project.display()
            )
        );
        let words = "word ".repeat(2_000);
        for other in [
            "# Goal\nFix the footer.",
            "The app crashes when I sign in; fix it.",
            words.as_str(),
        ] {
            let p = brief_prompt_for_file(other, file, project);
            assert!(!p.contains("APP.md"), "{p}");
            if other.len() <= INLINE_BRIEF_MAX {
                assert_eq!(
                    p,
                    format!(
                        "Your brief (from {}):\n\n{}\n\nWork in {}. {CHECK_WHOLE_TASK} {VERIFY_BEFORE_DONE} {NOBODY_HOME}",
                        file.display(),
                        other.trim(),
                        project.display()
                    )
                );
            } else {
                assert_eq!(p, brief_prompt_for_path(file, project));
            }
        }
    }

    /// The line of direction (docs/archive/LOG-2026-10-29-day.md, "One line of direction"): every walk-away prompt carries it once,
    /// right after the task and the folder and before the closing words and the app rule: a brief in the prompt, a brief
    /// by path and `run_brief`'s. It is one sentence about the task in general (not only a bug), within 40 tokens, and the
    /// chat lead's per-turn preamble and the harness notes do not carry it (each request there pays for them).
    #[test]
    fn every_walk_away_prompt_checks_the_whole_task_once_right_after_it() {
        let (file, project) = (Path::new("/briefs/goal.md"), Path::new("/work/site"));
        let after_folder = format!("Work in {}. {CHECK_WHOLE_TASK} ", project.display());
        let long = "word ".repeat(2_000);
        for brief in [
            "# Goal\nFix the footer.",
            "Make me a todo app.",
            long.as_str(),
        ] {
            let inline = brief.trim().len() <= INLINE_BRIEF_MAX;
            let path = file.display().to_string();
            for (how, p, task) in [
                (
                    "brief file",
                    brief_prompt_for_file(brief, file, project),
                    if inline { brief.trim() } else { path.as_str() },
                ),
                (
                    "by path",
                    brief_prompt_for_path(file, project),
                    path.as_str(),
                ),
                (
                    "run_brief",
                    brief_prompt(brief, project).unwrap(),
                    brief.trim(),
                ),
            ] {
                assert_eq!(p.matches(CHECK_WHOLE_TASK).count(), 1, "{how}: {p}");
                assert!(p.contains(&after_folder), "{how}: {p}");
                let at = p.find(CHECK_WHOLE_TASK).unwrap();
                assert!(p[..at].contains(task), "{how}: the task comes first: {p}");
                let end = p.find("When you finish").or(p.find("When you are done"));
                assert!(
                    end.is_some_and(|e| e > at),
                    "{how}: closing words after it: {p}"
                );
                if let Some(rule) = p.find(APP_RULE) {
                    assert!(rule > at, "{how}: the app rule stays last: {p}");
                }
            }
        }
        // One sentence, about the task in general, naming where the rest of the contract is written.
        let line = CHECK_WHOLE_TASK;
        assert!(line.ends_with('.'), "{line}");
        assert!(
            !line[..line.len() - 1].contains(['.', '!', '?', '\n']),
            "one sentence: {line}"
        );
        for part in [
            "Before you finish",
            "README",
            "the tests",
            "not only the task",
        ] {
            assert!(line.contains(part), "{part:?} in {line}");
        }
        assert!(!line.contains("bug"), "{line}");
        let tokens = sequence_core::context::estimate_tokens(line);
        assert!(tokens <= 40, "the line is {tokens} tokens: {line}");
        // Not in what a chat turn starts with, in any setting, first turn or not, nor in the harness notes.
        use sequence_core::context::{brief_in, preamble_with, Setting};
        for setting in [Setting::Chat, Setting::Group, Setting::Project] {
            for note in [false, true] {
                let p = preamble_with(note, Some(&brief_in(setting, None)));
                assert!(!p.contains(line) && !p.contains("README"), "{p}");
            }
        }
        for note in [
            sequence_core::context::HARNESS_TOOLS_NOTE,
            sequence_core::context::LEAF_TOOLS_NOTE,
            APP_RULE,
        ] {
            assert!(!note.contains("README"), "{note}");
        }
    }

    /// Rule 1 of docs/research/RESEARCH-ability-vs-cost-2026-10-30.md, verify before you stop: every walk-away prompt (a
    /// brief in the prompt, by path, and `run_brief`'s) carries once, right after the line that checks the whole task and
    /// before the closing words and the app rule, one sentence that holds the finish until the request was re-read and its
    /// checks ran on the last change, and asks the reply to name what was not verified. Within 40 tokens; chat turns and
    /// the harness notes do not carry it (each request there pays for them).
    #[test]
    fn every_walk_away_prompt_holds_the_finish_until_the_checks_ran() {
        let line = VERIFY_BEFORE_DONE;
        let (file, project) = (Path::new("/briefs/goal.md"), Path::new("/work/site"));
        let long = "word ".repeat(2_000);
        for brief in [
            "# Goal\nFix the footer.",
            "Make me a todo app.",
            long.as_str(),
        ] {
            for (how, p) in [
                ("brief file", brief_prompt_for_file(brief, file, project)),
                ("by path", brief_prompt_for_path(file, project)),
                ("run_brief", brief_prompt(brief, project).unwrap()),
            ] {
                assert_eq!(p.matches(line).count(), 1, "{how}: {p}");
                assert!(
                    p.contains(&format!("{CHECK_WHOLE_TASK} {line} ")),
                    "{how}: right after the whole-task line: {p}"
                );
                let at = p.find(line).unwrap();
                let end = p.find("When you finish").or(p.find("When you are done"));
                assert!(
                    end.is_some_and(|e| e > at),
                    "{how}: closing words after it: {p}"
                );
                if let Some(rule) = p.find(APP_RULE) {
                    assert!(rule > at, "{how}: the app rule stays last: {p}");
                }
            }
        }
        // One sentence: hold the finish, re-read the request, run the checks, name what was not verified.
        assert!(line.ends_with('.'), "{line}");
        assert!(
            !line[..line.len() - 1].contains(['.', '!', '?', '\n']),
            "one sentence: {line}"
        );
        for part in [
            "Do not finish until",
            "re-read the request",
            "run the checks",
            "tests",
            "build",
            "final message",
            "did not verify",
        ] {
            assert!(line.contains(part), "{part:?} in {line}");
        }
        let tokens = sequence_core::context::estimate_tokens(line);
        assert!(tokens <= 40, "the line is {tokens} tokens: {line}");
        use sequence_core::context::{brief_in, preamble_with, Setting};
        for setting in [Setting::Chat, Setting::Group, Setting::Project] {
            for note in [false, true] {
                let p = preamble_with(note, Some(&brief_in(setting, None)));
                assert!(!p.contains(line) && !p.contains("did not verify"), "{p}");
            }
        }
        for note in [
            sequence_core::context::HARNESS_TOOLS_NOTE,
            sequence_core::context::LEAF_TOOLS_NOTE,
            APP_RULE,
        ] {
            assert!(!note.contains("did not verify"), "{note}");
        }
    }

    /// The rule's budget: the plan lets it cost the lean prompt about 80 tokens (`estimate_tokens`, 4 bytes a token, the
    /// estimate the harness ceilings use), and it names each part of the contract the bench check and the preview read.
    #[test]
    fn the_app_rule_stays_within_80_tokens_and_names_each_part_of_the_contract() {
        let tokens = sequence_core::context::estimate_tokens(APP_RULE);
        assert!(tokens <= 80, "the app rule is {tokens} tokens: {APP_RULE}");
        for part in [
            "APP.md",
            "Start: `",
            "Port: ",
            "Try: ",
            "in the background",
            "answers",
            "stop it before you finish",
            "keep it running",
            "App: http://localhost:",
        ] {
            assert!(APP_RULE.contains(part), "{part:?} in {APP_RULE}");
        }
    }

    /// An app brief asks for a new app, site, page or interface ("an app", "a web page", "into a phone-friendly web app");
    /// a brief about an app that exists ("the app", "my app", "a bug in the app") is not one.
    #[test]
    fn a_brief_asks_for_an_app_when_it_asks_for_a_new_one() {
        for yes in [
            "Turn this repository into an app I can use on my phone. Do not ask me anything.",
            "Make me a todo app.",
            "Build a website for my bakery.",
            "Create a small web page that converts units.",
            "Turn the CLI into a simple, phone-friendly web app",
            "Give this library a UI.",
            "Make a dashboard for the usage numbers.",
            "BUILD AN APP",
            "Write a new front end for the API.",
        ] {
            assert!(asks_for_app(yes), "{yes}");
        }
        for no in [
            "# Goal\nFix the footer.",
            "The app crashes when I sign in; fix it.",
            "Fix a bug in the app.",
            "Make my app faster.",
            "Update the website's copyright year.",
            "Write a unit test for the parser.",
            "Apply the patch to the application.",
            "Read the apps folder and list what is in it.",
            "Fix a call site in the web server.",
            "",
        ] {
            assert!(!asks_for_app(no), "{no}");
        }
    }

    /// The `App:` line the app rule asks a reply to end with, read back for the preview pane (slice 3) and the report's
    /// `app_url`: lenient on the Markdown agents put around it, and the last one wins (the port the agent settled on).
    #[test]
    fn the_app_line_is_read_from_a_reply_in_the_shapes_agents_write_it() {
        for (reply, want) in [
            (
                "Built it.\nApp: http://localhost:4391/",
                "http://localhost:4391/",
            ),
            ("App: http://127.0.0.1:5173", "http://127.0.0.1:5173/"),
            (
                "Done.\n\n**App:** http://localhost:3000/\n",
                "http://localhost:3000/",
            ),
            (
                "- **App**: `http://localhost:8080/index.html`.",
                "http://localhost:8080/index.html",
            ),
            ("> app: <http://[::1]:4000/>", "http://[::1]:4000/"),
            (
                "App: [http://localhost:3000/](http://localhost:3000/)",
                "http://localhost:3000/",
            ),
            (
                "App: [open it](https://localhost:8443/app?x=1)",
                "https://localhost:8443/app?x=1",
            ),
            // A server bound to every address is opened on this machine's: browsers refuse 0.0.0.0.
            (
                "APP: http://0.0.0.0:4391/ (stopped; APP.md says how to start it)",
                "http://127.0.0.1:4391/",
            ),
            (
                "App: http://LOCALHOST:4391/\r\nThat is all.\r\n",
                "http://localhost:4391/",
            ),
            (
                "App: http://localhost:3000/\nPort 3000 was taken.\nApp: http://localhost:3001/",
                "http://localhost:3001/",
            ),
        ] {
            assert_eq!(app_url(reply).as_deref(), Some(want), "{reply}");
        }
    }

    /// No URL unless a line says `App:` and points at this machine with a usable port: the rule's own template, an app
    /// named mid-sentence, another label, another host (a name that only starts with localhost, a user part, a LAN
    /// address), a port out of range and another scheme are all `None`, so a reply can never point the pane elsewhere.
    #[test]
    fn a_reply_with_no_app_line_or_one_that_points_elsewhere_has_no_app_url() {
        for reply in [
            "",
            "Fixed the footer. Nothing is left.",
            APP_RULE,
            "App: http://localhost:<n>/",
            "App: none, the build is broken.",
            "The app: http://localhost:3000/",
            "Application: http://localhost:3000/",
            "Apps: http://localhost:3000/",
            "Open http://localhost:3000/ to try it.",
            "App: https://example.com/",
            "App: http://localhost.example.com:3000/",
            "App: http://localhost@example.com/",
            "App: http://localhost:3000@example.com/",
            "App: http://192.168.1.20:3000/",
            "App: http://localhost:99999/",
            "App: http://localhost:0/",
            "App: http://localhost:+80/",
            "App: file:///C:/app/index.html",
            "App: javascript:alert(1)",
        ] {
            assert_eq!(app_url(reply), None, "{reply}");
        }
    }

    /// The report JSON gives the reply's App line as `app_url` to whoever reads it by machine (the bench, the preview
    /// pane), and null when there is none: the key is always there.
    #[test]
    fn the_report_json_carries_the_app_url_or_null() {
        let report = |reply: &str| BriefReport {
            agent: "claude".into(),
            project: "/work/roman".into(),
            outcome: crate::failover::Outcome::Finished,
            reply: reply.into(),
            seconds: 1,
            events: 2,
            sub_done: 0,
            sub_failed: 0,
            unanswered: vec![],
            tokens: BriefTokens::default(),
            own_servers: vec![],
        };
        // The agent's own connectors get one line, with the ones that waited for a sign-in marked.
        let mut own = report("Done.");
        own.own_servers = vec![("higgsfield".into(), true), ("notion".into(), false)];
        assert!(
            super::report(&own).contains(
                "Its own connectors (not Nova's): higgsfield (waited for a sign-in), notion"
            ),
            "{}",
            super::report(&own)
        );
        assert!(!super::report(&report("Done.")).contains("own connectors"));
        let app = report_json(&report("Built it.\nApp: http://localhost:4391/"));
        assert_eq!(app["app_url"], "http://localhost:4391/", "{app}");
        let none = report_json(&report("Fixed the footer."));
        assert!(
            none.get("app_url").is_some_and(serde_json::Value::is_null),
            "{none}"
        );
    }
}
