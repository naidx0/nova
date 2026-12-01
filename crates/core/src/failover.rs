//! Cross-agent failover policy. When an agent (for example Claude Code) runs out of plan usage in the
//! middle of a thread, and the project allows it, the thread continues on a *different* agent (for
//! example Codex). This module only decides; it never touches credentials or accounts. Failover is
//! between providers: another account of the same provider is never a candidate, because switching
//! accounts is a manual, user-initiated action.
use crate::detect::KNOWN;
use std::path::PathBuf;

/// A different agent the thread could continue on: detected on this machine and signed in.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub agent: String,
    pub program: PathBuf,
}

/// Does this error text say the plan's usage limit is used up? Matches the CLIs' own wording:
/// Claude "Claude AI usage limit reached|<reset>" and "5-hour limit reached", Codex
/// "You've hit your usage limit" (`usageLimitExceeded`). Phrases are exact on purpose: a transient
/// 429 ("Rate limit reached for ... tokens per min", "stream error: Rate limit reached") and a
/// context-window error ("Context limit reached") are not an exhausted plan.
/// Current Claude Code wording (plan 0.6): "You've hit your limit", "You've hit your session limit", "You're out of extra
/// usage", and "Limit reached" when it says when the limit resets. Gemini: its API's "Quota exceeded" and
/// `RESOURCE_EXHAUSTED`, which Gemini CLI passes on (a full disk's "Disk quota exceeded" is not one).
pub fn is_limit_message(message: &str) -> bool {
    let m = message.to_lowercase().replace('\u{2019}', "'");
    const PHRASES: &[&str] = &[
        "usage limit",
        "usagelimitexceeded",
        "usage_limit_exceeded",
        "5-hour limit reached",
        "5 hour limit reached",
        "weekly limit reached",
        "session limit reached",
        "opus limit reached",
        "sonnet limit reached",
        "you've hit your limit",
        "you've hit your session limit",
        "you've hit your weekly limit",
        "you've hit your opus limit",
        "you've hit your sonnet limit",
        "out of extra usage",
        "resource_exhausted",
        "insufficient_quota",
        "credit balance is too low",
        "billing hard limit",
        "payment required",
    ];
    PHRASES.iter().any(|k| m.contains(k))
        || (m.contains("limit reached") && m.contains("resets") && !m.contains("context"))
        || (m.contains("quota exceeded") && !m.contains("disk quota"))
        || (m.contains("quota reached") && !m.contains("disk quota"))
}

/// Is a whole turn's text only the agent's own used-up-quota notice? Antigravity (agy 1.5.13) says so as the turn's
/// sole message, a warning sign first ("⚠ Individual quota reached. … Resets in 1h38m55s."), and ends the turn
/// normally, with no error on the wire. Strict on purpose: the sign first, a limit's wording and a short text, so an
/// answer that talks about quotas is never taken for one.
pub fn is_quota_notice(text: &str) -> bool {
    let t = text.trim();
    t.starts_with('\u{26a0}') && t.chars().count() <= 400 && is_limit_message(t)
}

/// When the limit resets, as epoch seconds: Claude's `...limit reached|<epoch>` or a clock time such as
/// "resets 3pm" / "resets 3:30pm" (the next such time in the local zone).
pub fn reset_at(message: &str) -> Option<i64> {
    reset_at_in(
        message,
        jiff::Timestamp::now().as_second(),
        &jiff::tz::TimeZone::system(),
    )
}

fn reset_at_in(message: &str, now: i64, tz: &jiff::tz::TimeZone) -> Option<i64> {
    if let Some((_, tail)) = message.split_once('|') {
        let digits: String = tail
            .trim_start()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if let Ok(t) = digits.parse::<i64>() {
            return Some(t);
        }
    }
    let m = message.to_lowercase();
    let rest = m[m.find("resets")? + "resets".len()..].trim_start();
    // "Resets in 1h38m55s" (Antigravity): a length of time from now.
    if let Some(span) = rest.strip_prefix("in ") {
        let mut secs = 0i64;
        let mut num = String::new();
        let mut any = false;
        for c in span.trim_start().chars() {
            match c {
                '0'..='9' => num.push(c),
                'h' | 'm' | 's' | 'd' if !num.is_empty() => {
                    let n: i64 = num.parse().ok()?;
                    secs += n * match c {
                        'd' => 86_400,
                        'h' => 3_600,
                        'm' => 60,
                        _ => 1,
                    };
                    num.clear();
                    any = true;
                }
                _ => break,
            }
        }
        return any.then_some(now + secs);
    }
    let rest = rest.strip_prefix("at ").unwrap_or(rest).trim_start();
    let num: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ':')
        .collect();
    let pm = match rest[num.len()..].trim_start().get(..2)? {
        "am" => false,
        "pm" => true,
        _ => return None,
    };
    let (h, min) = match num.split_once(':') {
        Some((h, mi)) => (h.parse::<i8>().ok()?, mi.parse::<i8>().ok()?),
        None => (num.parse::<i8>().ok()?, 0),
    };
    if !(1..=12).contains(&h) || !(0..60).contains(&min) {
        return None;
    }
    let hour = h % 12 + if pm { 12 } else { 0 };
    let date = jiff::Timestamp::from_second(now)
        .ok()?
        .to_zoned(tz.clone())
        .date();
    for d in [date, date.tomorrow().ok()?] {
        let t = d
            .at(hour, min, 0, 0)
            .to_zoned(tz.clone())
            .ok()?
            .timestamp()
            .as_second();
        if t > now {
            return Some(t);
        }
    }
    None
}

/// Is this the CLI giving up on a rate limit (a 429 that outlived its own retries, "overloaded", "too many
/// requests")? Not an exhausted plan, but the turn cannot go on there either. A line that says the CLI is still
/// retrying is progress, not an end, and a full context window ("Context limit reached") is not a rate limit.
pub fn is_rate_limit_message(message: &str) -> bool {
    let m = message.to_lowercase();
    if m.contains("retrying") || m.contains("context limit") {
        return false;
    }
    const PHRASES: &[&str] = &[
        "rate limit",
        "rate_limit",
        "rate-limit",
        "ratelimit",
        "rate limited",
        "too many requests",
        "overloaded",
    ];
    PHRASES.iter().any(|k| m.contains(k))
}

/// Is this the CLI saying the context window is full? Not a plan limit and not a 429.
pub fn is_context_full_message(message: &str) -> bool {
    let m = message.to_lowercase();
    const PHRASES: &[&str] = &[
        "context limit",
        "context window",
        "prompt is too long",
        "maximum context",
        "exceeds the context",
        "context length exceeded",
        "too many tokens in the prompt",
    ];
    PHRASES.iter().any(|k| m.contains(k))
}

/// Why a thread leaves the agent it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The plan's usage is used up.
    Limit,
    /// The CLI gave up on a rate limit.
    RateLimit,
    /// The process died or could not take the prompt.
    Crash,
    /// The plan was nearly used up before the turn began (`pick_start`), so the turn starts elsewhere.
    Preempt,
    /// A service the turn uses (Gmail, Drive, Calendar) failed through this agent, or this agent does not have it: the
    /// next agent in the person's order for that service takes over.
    Service,
}

/// Short display name for a CLI kind ("claude" -> "Claude"); an agent the person added keeps its whole name ("My
/// Agent"), which is all it has; unknown kinds are returned as given.
pub fn agent_label(kind: &str) -> String {
    if let Some(p) = crate::providers::registry()
        .provider(kind)
        .filter(|p| p.local)
    {
        return p.name.clone();
    }
    match KNOWN.iter().find(|(k, _, _)| *k == kind) {
        // Short in a sentence ("Claude is signed out."), but whole where its first word alone names a model or plan.
        Some((_, name, _)) => [" Code", " CLI", " Agent"]
            .iter()
            .find_map(|s| name.strip_suffix(s))
            .unwrap_or(name)
            .to_string(),
        // A hidden provider (`providers::HIDDEN`) is not listed but still runs: the registry names it.
        None => crate::providers::registry()
            .provider(kind)
            .map_or_else(|| kind.to_string(), |p| p.name.clone()),
    }
}

/// The one-line note the UI shows when a thread moves agents.
pub fn note(from: &str, to: &str) -> String {
    format!(
        "{} hit its limit. Continuing on {}.",
        agent_label(from),
        agent_label(to)
    )
}

/// [`note`] for any [`Why`].
pub fn note_why(from: &str, to: &str, why: Why) -> String {
    let (f, t) = (agent_label(from), agent_label(to));
    match why {
        Why::Limit => note(from, to),
        Why::RateLimit => format!("{f} was rate limited. Continuing on {t}."),
        Why::Crash => format!("{f} stopped. Continuing on {t}."),
        Why::Preempt => format!("{f}'s plan was nearly used up. Starting on {t}."),
        Why::Service => format!("{f} could not use the service. Continuing on {t}."),
    }
}

/// The first candidate to continue on: not the agent that just hit its limit, not one already tried
/// in this turn. Candidates are listed in preference order by the caller.
pub fn pick_next<'a>(
    current: &str,
    tried: &[String],
    candidates: &'a [Candidate],
) -> Option<&'a Candidate> {
    candidates
        .iter()
        .find(|c| c.agent != current && !tried.contains(&c.agent))
}

/// How full a plan's window must be before a turn starts elsewhere: past this the agent is nearly out and the turn would
/// likely hit the limit mid-way, which is what failover is for after the fact.
pub const PREEMPT_AT: f64 = 95.0;

/// Plan-aware start (ahead of failover): before a turn begins on `current`, if its plan is nearly used up
/// (`used(current)` at or above `max_used`, percent) pick the candidate with the most room instead. `used` gives an agent's
/// worst current window in percent, or `None` when nothing fresh is known. Never moves on a guess: an unknown reading for
/// `current` stays put, and a candidate with no reading is never chosen (failover still catches a real limit). A candidate
/// at or over `max_used` is not chosen; ties keep the caller's preference order.
pub fn pick_start<'a>(
    current: &str,
    candidates: &'a [Candidate],
    used: impl Fn(&str) -> Option<f64>,
    max_used: f64,
) -> Option<&'a Candidate> {
    if used(current).is_none_or(|u| u < max_used) {
        return None;
    }
    let mut best: Option<(&Candidate, f64)> = None;
    for c in candidates.iter().filter(|c| c.agent != current) {
        let Some(u) = used(&c.agent) else { continue };
        if u < max_used && best.is_none_or(|(_, b)| u < b) {
            best = Some((c, u));
        }
    }
    best.map(|(c, _)| c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn cand(agent: &str) -> Candidate {
        Candidate {
            agent: agent.into(),
            program: format!("/bin/{agent}").into(),
        }
    }

    /// A sentence names an agent short ("Claude is signed out."), but never short enough to name a model or plan:
    /// the `grok` CLI stays Grok Build, since Grok alone is xAI's model.
    #[test]
    fn a_short_agent_name_keeps_grok_build_whole() {
        assert_eq!(agent_label("claude"), "Claude");
        assert_eq!(agent_label("codex"), "Codex");
        assert_eq!(agent_label("grok"), "Grok Build");
    }

    #[test]
    fn limit_wording_from_both_clis_matches_and_plain_errors_do_not() {
        for yes in [
            "Claude AI usage limit reached|1893456000",
            "5-hour limit reached - resets 3pm",
            "You've hit your usage limit. Try again later.",
            "usageLimitExceeded",
        ] {
            assert!(is_limit_message(yes), "{yes}");
        }
        for no in [
            "",
            "spawn failed: not found",
            "API Error: 429 rate limited, retrying",
            "tool failed: permission denied",
        ] {
            assert!(!is_limit_message(no), "{no}");
        }
    }

    /// Plan 0.6: Claude Code's current wording for a used-up plan, and Gemini's quota error (its API status
    /// `RESOURCE_EXHAUSTED`, as Gemini CLI passes it on), end a turn as a limit. Ordinary text about limits and quotas,
    /// a full disk and a full context do not.
    #[test]
    fn current_claude_wording_and_gemini_quota_errors_are_limits() {
        for yes in [
            "You've hit your limit \u{2219} resets 3pm (UTC)",
            "You\u{2019}ve hit your limit, resets 3pm",
            "You've hit your session limit \u{2219} resets 2am",
            "You've hit your weekly limit \u{2219} resets Nov 3, 9am",
            "You've hit your Opus limit \u{2219} resets Nov 3, 9am",
            "Opus weekly limit reached \u{2219} resets Nov 3, 9am",
            "Limit reached \u{2219} resets 5pm \u{2219} /upgrade to Max",
            "You're out of extra usage \u{2219} resets 3pm",
            "Quota exceeded for quota metric 'Gemini 2.5 Pro Requests' and limit 'Gemini 2.5 Pro Requests per day per user per tier'",
            r#"{"error":{"code":429,"message":"Resource has been exhausted (e.g. check quota).","status":"RESOURCE_EXHAUSTED"}}"#,
        ] {
            assert!(is_limit_message(yes), "{yes}");
        }
        for no in [
            "I raised the limit in config.ts and added a quota check.",
            "Context limit reached",
            "write failed: Disk quota exceeded",
            "Limit reached for this page; showing the first 50 results",
            "API Error: 500 Internal server error (fake)",
        ] {
            assert!(!is_limit_message(no), "{no}");
        }
    }

    #[test]
    fn rate_limit_wording_matches_a_final_429_but_not_a_retry_or_a_full_context() {
        for yes in [
            "API Error: 429 Rate limit reached for requests",
            "rate_limit_error: This request would exceed the rate limit",
            "stream error: Rate limit reached",
            "Too many requests",
            "Overloaded",
        ] {
            assert!(is_rate_limit_message(yes), "{yes}");
        }
        for no in [
            "",
            "API Error: 429 rate limited, retrying in 2s",
            "Context limit reached",
            "spawn failed: not found",
            "Claude AI usage limit reached|1893456000",
        ] {
            assert!(!is_rate_limit_message(no), "{no}");
        }
        assert_eq!(
            note_why("claude", "codex", Why::RateLimit),
            "Claude was rate limited. Continuing on Codex."
        );
        assert_eq!(
            note_why("claude", "codex", Why::Crash),
            "Claude stopped. Continuing on Codex."
        );
        assert_eq!(
            note_why("claude", "codex", Why::Limit),
            note("claude", "codex")
        );
    }

    #[test]
    fn api_key_quota_and_billing_errors_are_an_exhausted_plan() {
        for yes in [
            "Error code: 429 - insufficient_quota",
            "Your credit balance is too low to access the Anthropic API",
            "You have reached your billing hard limit",
            "402 Payment Required",
        ] {
            assert!(is_limit_message(yes), "{yes}");
        }
        for no in [
            "Disk quota exceeded",
            "Context limit reached",
            "Rate limit reached for tokens per min",
        ] {
            assert!(!is_limit_message(no), "{no}");
        }
    }

    #[test]
    fn context_full_wording_matches_a_full_window_and_not_a_plan_limit() {
        for yes in [
            "Context limit reached",
            "This model's context window is full",
            "prompt is too long",
            "maximum context length exceeded",
            "Request exceeds the context",
            "context length exceeded",
            "too many tokens in the prompt",
        ] {
            assert!(is_context_full_message(yes), "{yes}");
            assert!(!is_limit_message(yes), "{yes}");
            assert!(!is_rate_limit_message(yes), "{yes}");
        }
        for no in [
            "Claude AI usage limit reached|1893456000",
            "You've hit your usage limit",
            "API Error: 429 Rate limit reached for requests",
            "spawn failed: not found",
        ] {
            assert!(!is_context_full_message(no), "{no}");
        }
    }

    /// Antigravity says its quota is used up as the turn's only message, a warning sign first, and ends the turn
    /// normally (agy 1.5.13, real, Nov 22 2026). That notice is a limit, with its reset read from "Resets in"; a real
    /// answer that only talks about quotas or limits is not one.
    #[test]
    fn a_turn_that_is_only_a_quota_notice_is_a_limit_and_says_when_it_resets() {
        let agy = "\n\u{26a0} Individual quota reached. Please upgrade your subscription to increase your limits. Resets in 1h38m55s.\n";
        assert!(is_quota_notice(agy));
        assert!(is_limit_message(agy));
        let now = 1_800_000_000;
        assert_eq!(
            reset_at_in(agy, now, &jiff::tz::TimeZone::UTC),
            Some(now + 3600 + 38 * 60 + 55)
        );
        assert_eq!(
            reset_at_in("Resets in 45m.", now, &jiff::tz::TimeZone::UTC),
            Some(now + 45 * 60)
        );
        for answer in [
            "A usage limit is how much of the plan you can use; the quota reached its cap yesterday.",
            "Individual quota reached means the plan is used up.",
            "\u{26a0} Heads up: the tests are slow.",
            "Your disk quota reached its cap.",
        ] {
            assert!(!is_quota_notice(answer), "{answer}");
        }
        let long = format!("\u{26a0} Individual quota reached. {}", "word ".repeat(200));
        assert!(
            !is_quota_notice(&long),
            "a long turn is an answer, not a notice"
        );
    }

    #[test]
    fn reset_at_reads_the_epoch_and_the_clock_forms() {
        let utc = jiff::tz::TimeZone::UTC;
        // 2030-01-01 12:00:00 UTC
        let now = 1_893_499_200;
        assert_eq!(
            reset_at_in("Claude AI usage limit reached|1893456000", now, &utc),
            Some(1_893_456_000)
        );
        // same day 15:00 is after noon; 3am rolls to tomorrow
        assert_eq!(
            reset_at_in("5-hour limit reached - resets 3pm", now, &utc),
            Some(now + 3 * 3600)
        );
        assert_eq!(
            reset_at_in("Limit reached, resets 3:30am", now, &utc),
            Some(now + 15 * 3600 + 1800)
        );
        assert_eq!(reset_at_in("resets 12am", now, &utc), Some(now + 12 * 3600));
        assert_eq!(reset_at_in("usage limit", now, &utc), None);
        assert_eq!(reset_at_in("resets soon", now, &utc), None);
        assert_eq!(reset_at_in("resets 13pm", now, &utc), None);
        assert!(reset_at("limit reached|1893456000").is_some());
    }

    #[test]
    fn note_names_both_agents_in_one_line() {
        assert_eq!(
            note("claude", "codex"),
            "Claude hit its limit. Continuing on Codex."
        );
        assert_eq!(
            note("zed", "codex"),
            "zed hit its limit. Continuing on Codex."
        );
        assert!(!note("claude", "codex").contains('\n'));
    }

    #[test]
    fn next_candidate_is_another_agent_never_the_same_provider_or_a_tried_one() {
        let c = [cand("claude"), cand("codex"), cand("gemini")];
        assert_eq!(
            pick_next("claude", &["claude".into()], &c).unwrap().agent,
            "codex"
        );
        assert_eq!(
            pick_next("codex", &["claude".into(), "codex".into()], &c)
                .unwrap()
                .agent,
            "gemini"
        );
        assert!(pick_next("claude", &["claude".into()], &[cand("claude")]).is_none());
        assert!(
            pick_next(
                "codex",
                &["claude".into(), "codex".into()],
                &[cand("claude"), cand("codex")]
            )
            .is_none(),
            "an agent already tried this turn is not offered again"
        );
        assert!(pick_next("claude", &[], &[]).is_none());
    }

    proptest! {
        #[test]
        fn pick_next_property_skips_current_and_tried_agents(
            current in "[a-z]{0,5}",
            tried in prop::collection::vec("[a-z]{0,5}", 0..20),
            candidates in prop::collection::vec(("[a-z]{0,5}", "[a-z]{0,5}"), 0..20),
        ) {
            let candidates: Vec<_> = candidates
                .into_iter()
                .map(|(agent, program)| Candidate { agent, program: program.into() })
                .collect();

            if let Some(chosen) = pick_next(&current, &tried, &candidates) {
                prop_assert_ne!(&chosen.agent, &current);
                prop_assert!(!tried.contains(&chosen.agent));
            }
        }

        #[test]
        fn pick_next_property_returns_first_eligible_candidate(
            current in "[a-z]{0,5}",
            tried in prop::collection::vec("[a-z]{0,5}", 0..20),
            candidates in prop::collection::vec(("[a-z]{0,5}", "[a-z]{0,5}"), 0..20),
        ) {
            let candidates: Vec<_> = candidates
                .into_iter()
                .map(|(agent, program)| Candidate { agent, program: program.into() })
                .collect();
            let expected = candidates
                .iter()
                .find(|candidate| candidate.agent != current && !tried.contains(&candidate.agent));

            prop_assert_eq!(pick_next(&current, &tried, &candidates), expected);
        }
    }
    fn gauge<'a>(table: &'a [(&'a str, Option<f64>)]) -> impl Fn(&str) -> Option<f64> + 'a {
        move |a| table.iter().find(|(n, _)| *n == a).and_then(|(_, u)| *u)
    }

    #[test]
    fn a_nearly_full_plan_starts_the_turn_on_the_candidate_with_most_room() {
        let cands = [cand("codex"), cand("gemini")];
        let table = [
            ("claude", Some(98.0)),
            ("codex", Some(60.0)),
            ("gemini", Some(20.0)),
        ];
        let pick = pick_start("claude", &cands, gauge(&table), PREEMPT_AT).unwrap();
        assert_eq!(
            pick.agent, "gemini",
            "the one with the most room, not the first listed"
        );
    }

    #[test]
    fn it_never_moves_on_a_guess_or_when_there_is_room() {
        let cands = [cand("codex")];
        // Room on the current agent: stay.
        let table = [("claude", Some(40.0)), ("codex", Some(0.0))];
        assert!(pick_start("claude", &cands, gauge(&table), PREEMPT_AT).is_none());
        // Just under the line: stay. At the line: move.
        let table = [("claude", Some(94.9)), ("codex", Some(0.0))];
        assert!(pick_start("claude", &cands, gauge(&table), PREEMPT_AT).is_none());
        let table = [("claude", Some(95.0)), ("codex", Some(0.0))];
        assert!(pick_start("claude", &cands, gauge(&table), PREEMPT_AT).is_some());
        // Nothing known about the current agent: stay (a stale reading is no reason to move).
        let table = [("claude", None), ("codex", Some(0.0))];
        assert!(pick_start("claude", &cands, gauge(&table), PREEMPT_AT).is_none());
    }

    #[test]
    fn a_candidate_that_is_unknown_or_also_full_is_never_chosen() {
        let cands = [cand("codex"), cand("gemini")];
        let table = [
            ("claude", Some(99.0)),
            ("codex", None),
            ("gemini", Some(96.0)),
        ];
        assert!(pick_start("claude", &cands, gauge(&table), PREEMPT_AT).is_none());
        // The current agent is never its own candidate, and equal room keeps the caller's order.
        let cands = [cand("claude"), cand("codex"), cand("gemini")];
        let table = [
            ("claude", Some(99.0)),
            ("codex", Some(10.0)),
            ("gemini", Some(10.0)),
        ];
        assert_eq!(
            pick_start("claude", &cands, gauge(&table), PREEMPT_AT)
                .unwrap()
                .agent,
            "codex"
        );
    }
}
