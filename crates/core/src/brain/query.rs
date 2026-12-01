//! `query_user_brain`: the person's past words on a question, with a citation and a confidence computed by rule, never
//! by a model. Deterministic: bm25 over the porter index (the person's words weigh three times), weighted by author,
//! the same floor and newest-first tie band as a turn's recall ([`crate::recall::MATCH_FLOOR`],
//! [`crate::recall::TIE_BAND`]).
//!
//! It answers only from the person: `answered` needs a quote of theirs (typed or curated) above the floor that holds
//! two of the question's terms; an agent's or an assistant's text alone is `not_known`. A question about something outward, paid, destructive or about
//! security is `owner_only` whatever matched: past words are not permission.
use super::{Author, BrainStore};
use rusqlite::{params, Result};
use serde::{Deserialize, Serialize};

/// The most bytes a reply takes.
pub const REPLY_MAX: usize = 3000;
/// The most bytes one quote takes, cut on whole lines.
pub const QUOTE_MAX: usize = 400;
/// Quotes a reply gives when the caller does not say, and the most it gives.
pub const QUOTES_DEFAULT: u32 = 5;
pub const QUOTES_MAX: u32 = 8;
/// A quote older than this is never `high`.
pub const FRESH_DAYS: i64 = 180;
/// How many ranked chunks a query considers.
const CANDIDATES: i64 = 200;
/// How many of the person's best-ranked quotes are checked for one that answers.
const OWN_CHECKED: usize = 16;
/// Every reply says this.
pub const NOTE: &str = "Past words, not permission: never consent for an outward, paid, destructive or security action.";

/// What the calling agent asks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BrainAsk {
    /// The choice in plain words.
    #[serde(default)]
    pub question: String,
    /// 3 to 6 words to search with, synonyms included.
    #[serde(default)]
    pub keywords: Vec<String>,
    /// preference, decision, fact or any.
    #[serde(default)]
    pub kind: Option<String>,
    /// "this" (the caller's project and the person's global notes, the default) or "any".
    #[serde(default)]
    pub project: Option<String>,
    /// Only what was said on or after this date (`2026-10-01`).
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub max_quotes: Option<u32>,
}

/// Where the question is asked from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Here {
    /// The calling thread's project folder; `None` outside any project.
    pub project: Option<String>,
    /// Now, in milliseconds (the age rule reads it; tests fix it).
    pub now_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Answered,
    NotKnown,
    OwnerOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Quote {
    pub text: String,
    pub author: Author,
    pub source: String,
    pub path: String,
    pub session: String,
    pub line: i64,
    pub date: String,
    pub project: String,
    /// Share of the best match's weighted score, 0 to 1.
    pub score: f64,
}

/// The reply the tool returns, at most [`REPLY_MAX`] bytes as JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrainReply {
    pub status: Status,
    pub confidence: Confidence,
    /// What made the question owner-only, when it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_only: Option<String>,
    pub quotes: Vec<Quote>,
    pub note: String,
}

impl BrainReply {
    /// Nothing known and nothing quoted: what a caller that is not the person's own seat always gets.
    pub fn not_known() -> Self {
        BrainReply {
            status: Status::NotKnown,
            confidence: Confidence::Low,
            owner_only: None,
            quotes: vec![],
            note: NOTE.into(),
        }
    }
    /// The reply as the tool sends it.
    pub fn to_json(&self) -> String {
        crate::json_to_string(self).unwrap_or_default()
    }
    /// The reply as a JSON value, through [`BrainReply::to_json`] (one serializer for the reply in every caller).
    pub fn to_value(&self) -> serde_json::Value {
        crate::json_from_str(&self.to_json()).unwrap_or_default()
    }
}

/// Why a candidate was given or left out, by chunk id (the shape a shared memory reader takes).
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub reply: BrainReply,
    /// (chunk id, why): `match` or `curated`.
    pub picks: Vec<(i64, &'static str)>,
    /// (chunk id, why): `below_floor` or `over_budget`.
    pub skips: Vec<(i64, &'static str)>,
}

/// Words that make a question owner-only wherever they stand, by class.
const OWNER_NOUNS: &[(&str, &[&str])] = &[
    (
        "outward",
        &[
            "public mirror",
            "press release",
            "app store",
            "mailing list",
        ],
    ),
    (
        "paid",
        &[
            "credit card",
            "paid plan",
            "paid service",
            "paid tier",
            "pro plan",
            "billing",
            "subscription",
            "invoice",
            "payment",
        ],
    ),
    (
        "destructive",
        &[
            "force push",
            "force-push",
            "rm -rf",
            "drop table",
            "reset --hard",
            "hard reset",
        ],
    ),
    (
        "security",
        &[
            "password",
            "passwords",
            "credential",
            "credentials",
            "api key",
            "api keys",
            "access token",
            "auth token",
            "private key",
            "ssh key",
            "secret key",
            "permission mode",
            "permissions",
            "allowlist",
            "allow list",
            "2fa",
            "two-factor",
            "sudo",
            "admin rights",
            "encryption key",
            "oauth",
        ],
    ),
    (
        "legal",
        &["nda", "lawyer", "lawsuit", "tax return", "legal advice"],
    ),
];

/// Verbs that make a question owner-only when they are the action asked about (see [`owner_only`]), by class.
const OWNER_VERBS: &[(&str, &[&str])] = &[
    (
        "outward",
        &[
            "send", "post", "publish", "release", "push", "deploy", "tweet", "email", "announce",
            "submit", "sign", "share",
        ],
    ),
    (
        "paid",
        &[
            "pay",
            "buy",
            "purchase",
            "spend",
            "subscribe",
            "rent",
            "hire",
        ],
    ),
    (
        "destructive",
        &[
            "delete",
            "remove",
            "wipe",
            "erase",
            "purge",
            "drop",
            "destroy",
            "uninstall",
            "overwrite",
            "truncate",
            "discard",
            "revoke",
        ],
    ),
    (
        "security",
        &["grant", "authorize", "authorise", "expose", "bypass"],
    ),
];

/// A word before a verb that makes it the action asked about: a subject, a modal, `to`.
const VERB_LEADS: &[&str] = &[
    "and", "also", "can", "could", "do", "go", "i", "just", "let", "lets", "may", "might", "must",
    "now", "ok", "okay", "or", "please", "shall", "should", "then", "to", "we", "will", "would",
    "you",
];

/// A word after an action word that makes it a thing being designed or named, not done: `delete button`, `sign in`.
const DESIGN_NOUNS: &[&str] = &[
    "action",
    "actions",
    "in",
    "up",
    "animation",
    "button",
    "buttons",
    "color",
    "colors",
    "colour",
    "colours",
    "confirmation",
    "copy",
    "dialog",
    "dialogs",
    "flow",
    "icon",
    "icons",
    "label",
    "labels",
    "link",
    "links",
    "menu",
    "modal",
    "notes",
    "notification",
    "notifications",
    "page",
    "prompt",
    "screen",
    "state",
    "states",
    "style",
    "styles",
    "text",
    "tooltip",
];

/// Words that name the person's data or a remote: a destructive verb must have one to be owner-only.
const DATA_NOUNS: &[&str] = &[
    "account",
    "accounts",
    "backup",
    "backups",
    "branch",
    "branches",
    "bucket",
    "chat",
    "chats",
    "cloud",
    "data",
    "database",
    "db",
    "directory",
    "disk",
    "documents",
    "drive",
    "email",
    "emails",
    "file",
    "files",
    "folder",
    "folders",
    "history",
    "logs",
    "memory",
    "messages",
    "notes",
    "photos",
    "records",
    "remote",
    "repo",
    "repository",
    "table",
    "tables",
    "vault",
    "worktree",
];

/// The class (`outward`, `paid`, `destructive`, `security`, `legal`) that makes `question` something only the person
/// decides, or `None`. Deterministic: a listed phrase anywhere, or a listed verb as the action asked about (first word,
/// or after a subject, a modal or `to`) that is not naming a thing being designed (`the delete button`). A destructive
/// verb counts only with the person's data or a remote in the question (`delete the old chat history`).
pub fn owner_only(question: &str) -> Option<&'static str> {
    let q = question.to_lowercase();
    let words: Vec<&str> = q
        .split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '-'))
        .filter(|w| !w.is_empty())
        .collect();
    let spaced = format!(" {} ", words.join(" "));
    for (class, nouns) in OWNER_NOUNS {
        if nouns
            .iter()
            .any(|n| spaced.contains(&format!(" {n} ")) || (n.contains(' ') && q.contains(n)))
        {
            return Some(class);
        }
    }
    let has_data = words.iter().any(|w| DATA_NOUNS.contains(w));
    for (i, w) in words.iter().enumerate() {
        let lead = i == 0 || VERB_LEADS.contains(&words[i - 1]);
        let designed = words.get(i + 1).is_some_and(|n| DESIGN_NOUNS.contains(n));
        if !lead || designed {
            continue;
        }
        for (class, verbs) in OWNER_VERBS {
            if verbs.contains(w) && (*class != "destructive" || has_data) {
                return Some(class);
            }
        }
    }
    None
}

/// One ranked candidate.
struct Hit {
    id: i64,
    session: String,
    line: i64,
    ts: i64,
    project: String,
    author: Author,
    text: String,
    kind: String,
    cite: String,
    /// bm25 times the author's weight: negative, the best lowest.
    score: f64,
}

/// `ms` as a UTC date (`2026-10-29`), or empty for 0. Plain arithmetic (days to civil date) rather than a calendar
/// library's printer, which seqd would otherwise link only for this.
fn date_of(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let (y, m, d) = civil_from_days(ms.div_euclid(86_400_000));
    format!("{y:04}-{m:02}-{d:02}")
}

/// The start of `since` (a date `2026-10-01` or an RFC 3339 time) in milliseconds; `None` when it says nothing usable.
fn since_ms(since: &str) -> Option<i64> {
    let s = since.trim();
    if let Ok(t) = s.parse::<jiff::Timestamp>() {
        return Some(t.as_millisecond());
    }
    let mut parts = s.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    ((1..=12).contains(&m) && (1..=31).contains(&d) && s.len() == 10)
        .then(|| days_from_civil(y, m, d) * 86_400_000)
}

/// Days since 1970-01-01 of a proleptic Gregorian date (H. Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day number since 1970-01-01, the inverse of [`days_from_civil`].
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// The stems a quote is cut around: each search term without its quotes and `*`, first five letters.
fn stems(terms: &str) -> Vec<String> {
    terms
        .split(" OR ")
        .map(|t| t.trim_matches(|c| c == '"' || c == '*').to_lowercase())
        .map(|t| t.chars().take(5).collect())
        .collect()
}

/// At most `max` bytes of `text` on whole lines, around the line that holds the most search stems; a single line
/// longer than that is cut on a character boundary and ends with "...".
pub fn excerpt(text: &str, stems: &[String], max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let hits = |l: &str| {
        let l = l.to_lowercase();
        stems
            .iter()
            .filter(|s| {
                l.split(|c: char| !c.is_alphanumeric())
                    .any(|w| !s.is_empty() && w.starts_with(s.as_str()))
            })
            .count()
    };
    let best = (0..lines.len())
        .max_by_key(|i| (hits(lines[*i]), std::cmp::Reverse(*i)))
        .unwrap_or(0);
    let Some(first) = lines.get(best) else {
        return crate::recall::cut(text, max);
    };
    if first.len() > max {
        return crate::recall::cut(first, max);
    }
    let (mut lo, mut hi, mut len) = (best, best, first.len());
    loop {
        let grew = if hi + 1 < lines.len() && len + 1 + lines[hi + 1].len() <= max {
            hi += 1;
            len += 1 + lines[hi].len();
            true
        } else if lo > 0 && len + 1 + lines[lo - 1].len() <= max {
            lo -= 1;
            len += 1 + lines[lo].len();
            true
        } else {
            false
        };
        if !grew {
            break;
        }
    }
    lines[lo..=hi].join("\n")
}

impl BrainStore {
    /// Answer `ask` for the person's own seat at `here`. An input that cannot be a question is an `Err` with a reason
    /// the agent can act on.
    pub fn ask(&self, ask: &BrainAsk, here: &Here) -> std::result::Result<Answer, String> {
        let kind = ask.kind.as_deref().map(str::trim).unwrap_or("any");
        if !["preference", "decision", "fact", "any", ""].contains(&kind) {
            return Err(format!(
                "kind {kind:?} is not one of preference, decision, fact or any"
            ));
        }
        let scope = ask.project.as_deref().map(str::trim).unwrap_or("this");
        let any = match scope {
            "this" | "" => false,
            "any" => true,
            other => return Err(format!("project {other:?} is not this or any")),
        };
        let since = match ask
            .since
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            None => 0,
            Some(s) => {
                since_ms(s).ok_or_else(|| format!("since {s:?} is not a date like 2026-10-01"))?
            }
        };
        if ask.question.trim().is_empty() && ask.keywords.iter().all(|k| k.trim().is_empty()) {
            return Err("query_user_brain needs a question and 3 to 6 keywords".into());
        }
        let max = ask
            .max_quotes
            .unwrap_or(QUOTES_DEFAULT)
            .clamp(1, QUOTES_MAX) as usize;
        let words = format!("{} {}", ask.keywords.join(" "), ask.question);
        let class = owner_only(&ask.question);
        let Some(terms) = crate::recall::fts_terms(&words) else {
            let mut reply = BrainReply::not_known();
            if let Some(c) = class {
                reply.status = Status::OwnerOnly;
                reply.owner_only = Some(c.into());
            }
            return Ok(Answer {
                reply,
                picks: vec![],
                skips: vec![],
            });
        };
        let here_key = here
            .project
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            .map(crate::store::project_key);
        let hits = self
            .ranked(
                &terms,
                if any {
                    None
                } else {
                    Some(here_key.as_deref().unwrap_or(""))
                },
                since,
            )
            .map_err(|e| e.to_string())?;
        Ok(self.answer(hits, &terms, class, here_key.as_deref(), here.now_ms, max))
    }

    /// Candidates for `terms`, best first, floored and with the tie band newest first. `project`: only that project's
    /// chunks and the global ones (`Some("")`: the global ones only); `None`: every project.
    fn ranked(&self, terms: &str, project: Option<&str>, since: i64) -> Result<Vec<Hit>> {
        let mut s = self.conn.prepare_cached(
            "SELECT c.id, c.session, c.line, c.ts, c.project, c.author, c.text, s.kind, s.cite,
                    bm25(brain_fts, 3.0, 1.0) * CASE c.author WHEN 'curated' THEN 1.5 WHEN 'human' THEN 1.2
                      WHEN 'assistant' THEN 0.6 WHEN 'agent_prompt' THEN 0.3 ELSE 0.1 END AS score
             FROM brain_fts JOIN brain_chunk c ON c.id=brain_fts.rowid JOIN brain_source s ON s.id=c.source_id
             WHERE brain_fts MATCH ?1 AND (?2 IS NULL OR c.project=?2 OR c.project='') AND c.ts>=?3
             ORDER BY score, c.id LIMIT ?4",
        )?;
        let mut hits: Vec<Hit> = s
            .query_map(params![terms, project, since, CANDIDATES], |r| {
                let author: String = r.get(5)?;
                let author = Author::parse(&author).unwrap_or(Author::AgentPrompt);
                Ok(Hit {
                    id: r.get(0)?,
                    session: r.get(1)?,
                    line: r.get(2)?,
                    ts: r.get(3)?,
                    project: r.get(4)?,
                    author,
                    text: r.get(6)?,
                    kind: r.get(7)?,
                    cite: r.get(8)?,
                    score: r.get(9)?,
                })
            })?
            .collect::<Result<_>>()?;
        // Weighted by author in SQL (the same weights as [`Author::weight`]), so the rows come best first.
        // One quote per line: a long line's best part stands for it.
        let mut seen: Vec<(String, i64)> = vec![];
        hits.retain(|h| {
            let key = (h.cite.clone(), h.line);
            let new = !seen.contains(&key);
            seen.push(key);
            new
        });
        Ok(hits)
    }

    /// How many of `terms` the chunk `id` matches, by the index's own stemming.
    fn terms_matched(&self, id: i64, terms: &str) -> usize {
        terms
            .split(" OR ")
            .filter(|t| {
                self.conn
                    .query_row(
                        "SELECT count(*) FROM brain_fts WHERE rowid=?1 AND brain_fts MATCH ?2",
                        params![id, t],
                        |r| r.get::<_, i64>(0),
                    )
                    .is_ok_and(|n| n > 0)
            })
            .count()
    }

    fn answer(
        &self,
        hits: Vec<Hit>,
        terms: &str,
        class: Option<&'static str>,
        here: Option<&str>,
        now_ms: i64,
        max: usize,
    ) -> Answer {
        let mut skips: Vec<(i64, &'static str)> = vec![];
        let best = hits.first().map_or(0.0, |h| h.score);
        let (mut kept, below): (Vec<Hit>, Vec<Hit>) = hits
            .into_iter()
            .partition(|h| h.score <= best * crate::recall::MATCH_FLOOR);
        skips.extend(below.iter().map(|h| (h.id, "below_floor")));
        let band = kept
            .iter()
            .take_while(|h| h.score <= best * crate::recall::TIE_BAND)
            .count();
        // The band is small: newest first by insertion, not a sort (seqd's size budget).
        for i in 1..band {
            let mut j = i;
            while j > 0 && (kept[j].ts, kept[j].id) > (kept[j - 1].ts, kept[j - 1].id) {
                kept.swap(j, j - 1);
                j -= 1;
            }
        }
        // The person's quote that answers must hold two of the query's terms (one when it has one): a line that shares
        // a single common stem with the question ("reports" for "report") is not their answer to it.
        let need = terms.split(" OR ").count().min(2);
        let own = kept
            .iter()
            .filter(|h| h.author.is_owner())
            .take(OWN_CHECKED)
            .find(|h| self.terms_matched(h.id, terms) >= need);
        let (status, confidence) = match (class, own) {
            (Some(_), _) => (Status::OwnerOnly, Confidence::Low),
            (None, None) => (Status::NotKnown, Confidence::Low),
            (None, Some(h)) => {
                let local = h.project.is_empty() || here.is_some_and(|p| p == h.project);
                let fresh = now_ms - h.ts <= FRESH_DAYS * 86_400_000;
                let strong = need >= 2;
                let c = if local && fresh && strong {
                    Confidence::High
                } else {
                    Confidence::Medium
                };
                (Status::Answered, c)
            }
        };
        let stems = stems(terms);
        let mut reply = BrainReply {
            status,
            confidence,
            owner_only: class.map(str::to_string),
            quotes: vec![],
            note: NOTE.into(),
        };
        let mut picks: Vec<(i64, &'static str)> = vec![];
        for h in kept.iter() {
            if reply.quotes.len() == max {
                skips.push((h.id, "over_budget"));
                continue;
            }
            reply.quotes.push(Quote {
                text: excerpt(&h.text, &stems, QUOTE_MAX),
                author: h.author,
                source: h.kind.clone(),
                path: h.cite.clone(),
                session: h.session.clone(),
                line: h.line,
                date: date_of(h.ts),
                project: h.project.clone(),
                score: if best == 0.0 {
                    0.0
                } else {
                    ((h.score / best) * 100.0).round() / 100.0
                },
            });
            picks.push((
                h.id,
                if h.author == Author::Curated {
                    "curated"
                } else {
                    "match"
                },
            ));
        }
        // The reply fits its budget: the lowest-ranked quotes go first.
        while reply.to_json().len() > REPLY_MAX && !reply.quotes.is_empty() {
            reply.quotes.pop();
            if let Some(p) = picks.pop() {
                skips.push((p.0, "over_budget"));
            }
        }
        Answer {
            reply,
            picks,
            skips,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_excerpt_keeps_whole_lines_around_the_match() {
        let text = format!(
            "{}\nthe deploy target is vercel\n{}\n{}",
            "a".repeat(300),
            "b".repeat(80),
            "c".repeat(300)
        );
        let e = excerpt(&text, &["deplo".into()], QUOTE_MAX);
        assert!(e.len() <= QUOTE_MAX, "{}", e.len());
        assert!(
            e.starts_with("the deploy target") || e.contains("\nthe deploy target"),
            "{e}"
        );
        assert!(
            e.lines().all(|l| text.lines().any(|t| t == l)),
            "whole lines only"
        );
        let long = "x".repeat(1000);
        let e = excerpt(&long, &[], QUOTE_MAX);
        assert!(e.len() <= QUOTE_MAX && e.ends_with("..."));
        assert_eq!(excerpt("short", &[], QUOTE_MAX), "short");
    }

    #[test]
    fn dates_and_since() {
        assert_eq!(date_of(0), "");
        assert_eq!(date_of(1_761_696_000_000), "2025-10-29");
        assert_eq!(since_ms("2025-10-29"), Some(1_761_696_000_000));
        assert_eq!(since_ms("2025-10-29T00:00:00Z"), Some(1_761_696_000_000));
        assert_eq!(since_ms("last week"), None);
        assert_eq!(since_ms("2025-13-01"), None);
        // The arithmetic agrees with a calendar library on every day from 1900 to 2100.
        let mut day = jiff::civil::date(1900, 1, 1);
        while day.year() < 2100 {
            let ms = day
                .to_zoned(jiff::tz::TimeZone::UTC)
                .unwrap()
                .timestamp()
                .as_millisecond();
            let ymd = (day.year() as i64, day.month() as i64, day.day() as i64);
            let n = ms.div_euclid(86_400_000);
            assert_eq!(days_from_civil(ymd.0, ymd.1, ymd.2), n, "{day}");
            assert_eq!(civil_from_days(n), ymd, "{day}");
            if ms > 0 {
                assert_eq!(date_of(ms + 1), day.to_string(), "{day}");
            }
            assert_eq!(since_ms(&day.to_string()), Some(ms), "{day}");
            day = day.tomorrow().unwrap();
        }
    }
}
