//! Proof records for the Trace page (docs/TRACE.md).
//!
//! The model is the one of docs/RESEARCH-pdd.md section 10b (in the research checkout): a claim, the evidence Sequence itself
//! observed for it, and a verdict that never says more than the evidence does. The store gathers what a thread left behind
//! (its stored events, the step outputs this machine kept, its artifacts, the gate runs of its project) and [`build_docs`]
//! turns that into one record per document the agents wrote: the steps that produced it, the evidence (commands with exit
//! codes, output hashes and times, the diff, a base-versus-head control where one exists) and a verdict per claim.
//!
//! Everything here is pure: nothing runs a command, reads a file or asks a model.
use crate::event::{AgentEvent, StepKind, StepStatus};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt::Write as _;

// ---------------------------------------------------------------- hashing, size cap, secrets

/// SHA-256 of `bytes` as 64 lowercase hex digits.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(64);
    for b in Sha256::digest(bytes) {
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// Most bytes of a step's output that are kept: the first [`OUTPUT_HEAD`] and the last ones, with one line between them that
/// says how many bytes were cut. The hash is always of the whole output.
pub const OUTPUT_MAX: usize = 16 * 1024;
const OUTPUT_HEAD: usize = 4 * 1024;
/// Room for the marker line (`[N bytes cut]` and its two line breaks, N up to 20 digits), so a cut output with its
/// marker is at most [`OUTPUT_MAX`] bytes and cutting it again changes nothing (security review of ux-w17, M2).
const MARKER_ROOM: usize = 34;

/// `text` cut to at most [`OUTPUT_MAX`] bytes, the marker line included, on character boundaries; `true` when something
/// was cut.
pub fn cap_output(text: &str) -> (String, bool) {
    if text.len() <= OUTPUT_MAX {
        return (text.to_string(), false);
    }
    let mut head = OUTPUT_HEAD;
    while !text.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = text.len() - (OUTPUT_MAX - OUTPUT_HEAD - MARKER_ROOM);
    while !text.is_char_boundary(tail) {
        tail += 1;
    }
    let cut = tail - head;
    (
        format!("{}\n[{cut} bytes cut]\n{}", &text[..head], &text[tail..]),
        true,
    )
}

/// A step event as it may leave the proof store (the page, the message history, peers): only a command keeps its
/// output's hash (the evidence the trace links to). Any other step's hash, a file read's above all, would let whoever
/// sees it confirm a guess about a short secret in what was read, so it stays in this machine's proof record only
/// (security review of ux-w17, L3). Every other event passes as it is.
pub fn shared_step(mut ev: crate::AgentEvent) -> crate::AgentEvent {
    if let crate::AgentEvent::Step {
        kind, output_hash, ..
    } = &mut ev
    {
        if *kind != crate::StepKind::Term {
            *output_hash = None;
        }
    }
    ev
}

/// The copy of a command's output a step event keeps: redacted first, then cut (security review of ux-w17, L1), so a
/// secret that straddles the cut (a private key whose END line falls in the cut part) is still found whole.
pub fn keep_output(text: &str) -> String {
    cap_output(&redact(text)).0
}

/// A command's whole output in a few words: how its tests went, or how many lines it printed.
pub fn outcome(output: &str) -> String {
    // "test result: ok. 48 passed; 2 failed;" comes once for each program Cargo tests; other runners say it once.
    let number = |line: &str, word: &str| -> Option<u64> {
        let mut words = line.split_whitespace().peekable();
        while let Some(n) = words.next() {
            let next = words.peek().map(|w| w.trim_end_matches([',', ';', '.']));
            if next == Some(word) {
                return n.parse().ok();
            }
        }
        None
    };
    // One pass, and only a line that names a count is split into words: a build's output is long.
    let (mut lines, mut sums, mut last) = (0u64, [None; 2], [None; 2]);
    let mut blank = 0;
    for line in output.lines() {
        // Empty lines at the end are not counted.
        match line.trim().is_empty() {
            true => blank += 1,
            false => (lines, blank) = (lines + blank + 1, 0),
        }
        if !line.contains("passed") && !line.contains("failed") {
            continue;
        }
        let counts = ["passed", "failed"].map(|word| number(line, word));
        if counts == [None; 2] {
            continue;
        }
        last = counts;
        if line.starts_with("test result:") {
            for (sum, n) in sums.iter_mut().zip(counts) {
                *sum = Some(sum.unwrap_or(0) + n.unwrap_or(0));
            }
        }
    }
    let counts = if sums == [None; 2] { last } else { sums };
    match counts.map(|n| n.unwrap_or(0)) {
        [0, 0] => {}
        [passed, 0] => return format!("{passed} passed"),
        [0, failed] => return format!("{failed} failed"),
        [passed, failed] => return format!("{failed} failed, {passed} passed"),
    }
    match lines {
        0 => "no output".into(),
        1 => "1 line".into(),
        n => format!("{n} lines"),
    }
}

/// What a secret is replaced with (the same word the page export uses, app/ui/src/pages.ts).
pub const REDACTED: &str = "[redacted]";

/// Secrets and email addresses out of a text that is kept: private key blocks, provider keys and tokens (OpenAI and
/// Anthropic `sk-`, GitHub, Slack, AWS, Google, Hugging Face), JWTs, `password=` and `Authorization` values, emails. Like
/// `redact` in app/ui/src/pages.ts, written without a regex engine so the core stays small.
pub fn redact(text: &str) -> String {
    redact_emails(&redact_secrets(text))
}

/// [`redact`] without the email pass: private key blocks, provider keys and tokens, JWTs and `password=`-style values only.
/// The detector a typed note is checked with (nightly ticket 50): the person wrote it on purpose, so an address in it (a
/// client's) is theirs to keep, while a key in it would go to the model vendor on every turn and sit in plain SQLite.
/// One detector with [`redact`], so a shape added to one is found by both.
pub fn redact_secrets(text: &str) -> String {
    redact_url_passwords(&redact_named(&redact_tokens(&redact_pem(text))))
}

/// The password of a URL's user part (`postgres://app:PASSWORD@db/app`, `mongodb+srv://u:PASSWORD@host`): a connection
/// string in a `.env` or a log keeps its scheme, user and host, never the password (ticket 143 redaction corpus).
fn redact_url_passwords(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut plain = 0;
    let mut from = 0;
    while let Some(k) = text[from..].find("://") {
        let at = from + k;
        from = at + 3;
        // A scheme: a letter, then letters, digits, `+`, `-` or `.`.
        let start = (0..at)
            .rev()
            .take_while(|&i| b[i].is_ascii_alphanumeric() || b"+-.".contains(&b[i]))
            .last();
        if !start.is_some_and(|s| b[s].is_ascii_alphabetic()) {
            continue;
        }
        let user_end = run_end(b, from, |c| {
            !c.is_ascii_whitespace() && !b"/?#@\"'<>".contains(&c)
        });
        if b.get(user_end) != Some(&b'@') {
            continue;
        }
        let Some(colon) = text[from..user_end].find(':') else {
            continue;
        };
        let pw = from + colon + 1;
        if pw == user_end || &text[pw..user_end] == REDACTED {
            continue;
        }
        out.push_str(&text[plain..pw]);
        out.push_str(REDACTED);
        plain = user_end;
        from = user_end;
    }
    out.push_str(&text[plain..]);
    out
}

/// What a typed note holds, for the warning at save: how many secrets [`redact_secrets`] found, and the text with each
/// replaced by [`REDACTED`] (what the Remove secret choice stores). With none found `cleaned` is `text` byte for byte.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SecretScan {
    pub count: usize,
    pub cleaned: String,
}

/// Scan a note the person typed. A `[redacted]` they typed themselves is not a find: only markers the scan added count.
pub fn scan_secrets(text: &str) -> SecretScan {
    let cleaned = redact_secrets(text);
    let count = cleaned
        .matches(REDACTED)
        .count()
        .saturating_sub(text.matches(REDACTED).count());
    SecretScan { count, cleaned }
}

fn word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The end of the run of bytes from `at` that `ok` accepts.
fn run_end(b: &[u8], at: usize, ok: impl Fn(u8) -> bool) -> usize {
    let mut i = at;
    while i < b.len() && ok(b[i]) {
        i += 1;
    }
    i
}

/// A private key block's label: `RSA PRIVATE KEY`, `OPENSSH PRIVATE KEY`, `PGP PRIVATE KEY BLOCK`.
fn key_label(label: &str) -> bool {
    (label.ends_with("PRIVATE KEY") || label.ends_with("PRIVATE KEY BLOCK"))
        && label.bytes().all(|c| c.is_ascii_uppercase() || c == b' ')
}

fn redact_pem(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("-----BEGIN ") {
        let after = &rest[i + 11..];
        // The label ends at its dashes or, when a paste cut them off, at the end of its line (878).
        let label = after.lines().next().and_then(|l| l.split("-----").next());
        let is_key = label.is_some_and(|l| key_label(l.trim_end_matches('-').trim_end()));
        // A key with no END line of its own (cut short, pasted in part) is redacted to the end of the text.
        let end = is_key.then(|| {
            let close = |e: usize| {
                let tail = &after[e + 9..];
                let close = tail.find("-----")?;
                key_label(&tail[..close]).then_some(i + 11 + e + 9 + close + 5)
            };
            after
                .find("-----END ")
                .and_then(close)
                .unwrap_or(rest.len())
        });
        match end {
            Some(stop) => {
                out.push_str(&rest[..i]);
                out.push_str(REDACTED);
                rest = &rest[stop..];
            }
            None => {
                out.push_str(&rest[..i + 11]);
                rest = &rest[i + 11..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A token that starts at `i` (a word boundary): its end, when one of the provider shapes matches.
fn token_at(b: &[u8], i: usize) -> Option<usize> {
    let s = &b[i..];
    let key = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'-';
    if s.starts_with(b"sk-") {
        let mut at = i + 3;
        for p in [&b"ant-"[..], b"proj-"] {
            if b[at..].starts_with(p) {
                at += p.len();
                break;
            }
        }
        let e = run_end(b, at, key);
        return (e - at >= 16).then_some(e);
    }
    if s.len() > 4 && s.starts_with(b"gh") && b"pousr".contains(&s[2]) && s[3] == b'_' {
        let e = run_end(b, i + 4, |c| c.is_ascii_alphanumeric());
        return (e - (i + 4) >= 20).then_some(e);
    }
    if s.starts_with(b"hf_") {
        let e = run_end(b, i + 3, |c| c.is_ascii_alphanumeric());
        // `hf_` and 34 letters (gitleaks `huggingface-access-token`).
        return (e - (i + 3) >= 34).then_some(e);
    }
    if s.starts_with(b"npm_") {
        let e = run_end(b, i + 4, |c| c.is_ascii_alphanumeric());
        // `npm_` and 36 letters or digits (gitleaks `npm-access-token`).
        return (e - (i + 4) >= 36).then_some(e);
    }
    if s.starts_with(b"github_pat_") {
        let e = run_end(b, i + 11, |c| c.is_ascii_alphanumeric() || c == b'_');
        return (e - (i + 11) >= 20).then_some(e);
    }
    if s.len() > 5 && s.starts_with(b"xox") && b"abposr".contains(&s[3]) && s[4] == b'-' {
        let e = run_end(b, i + 5, |c| c.is_ascii_alphanumeric() || c == b'-');
        return (e - (i + 5) >= 10).then_some(e);
    }
    // GitLab personal tokens, Stripe live keys, Google OAuth access tokens and Hugging Face org tokens, from the
    // shortest body each has (878; gitleaks `gitlab-pat`, `stripe-access-token`, `huggingface-organization-api-token`).
    let more: [(&[u8], usize); 5] = [
        (b"glpat-", 20),
        (b"sk_live_", 10),
        (b"rk_live_", 10),
        (b"ya29.", 20),
        (b"api_org_", 34),
    ];
    for (p, min) in more {
        if s.starts_with(p) {
            let e = run_end(b, i + p.len(), key);
            return (e - (i + p.len()) >= min).then_some(e);
        }
    }
    let exact = |prefix: &[u8], n: usize, ok: &dyn Fn(u8) -> bool| -> Option<usize> {
        if !s.starts_with(prefix) {
            return None;
        }
        let start = i + prefix.len();
        let e = start + n;
        (e <= b.len() && b[start..e].iter().all(|c| ok(*c)) && (e == b.len() || !word(b[e])))
            .then_some(e)
    };
    // AWS access key ids: long-term (`AKIA`) and temporary (`ASIA`).
    for id in [&b"AKIA"[..], b"ASIA"] {
        if let Some(e) = exact(id, 16, &|c| c.is_ascii_digit() || c.is_ascii_uppercase()) {
            return Some(e);
        }
    }
    if let Some(e) = exact(b"AIza", 35, &key) {
        return Some(e);
    }
    if s.starts_with(b"eyJ") {
        let a = run_end(b, i + 3, key);
        if a - (i + 3) >= 10 && b.get(a) == Some(&b'.') {
            let c = run_end(b, a + 1, key);
            if c - (a + 1) >= 10 && b.get(c) == Some(&b'.') {
                let d = run_end(b, c + 1, key);
                if d - (c + 1) >= 10 {
                    return Some(d);
                }
            }
        }
    }
    None
}

fn redact_tokens(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut i, mut plain) = (0, 0);
    while i < b.len() {
        if (i == 0 || !word(b[i - 1])) && b[i].is_ascii_alphabetic() {
            if let Some(e) = token_at(b, i) {
                out.push_str(&text[plain..i]);
                out.push_str(REDACTED);
                i = e;
                plain = e;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&text[plain..]);
    out
}

const NAMES: &[&str] = &[
    "password",
    "passwd",
    "pwd",
    "secret",
    "token",
    "api_key",
    "api-key",
    "apikey",
    "access_key",
    "access-key",
    "accesskey",
    "client_secret",
    "client-secret",
    "clientsecret",
    "secret_key",
    "secret-key",
    "secretkey",
    "private_key",
    "private-key",
    "privatekey",
    "authorization",
    "cookie",
];
const SCHEMES: &[&str] = &["bearer", "basic", "token", "digest"];

fn redact_named(text: &str) -> String {
    let b = text.as_bytes();
    let lower = text.to_ascii_lowercase();
    let l = lower.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut i, mut plain) = (0, 0);
    // A name is a whole identifier (letters, digits, `_`, `-`) or its last part after a `_` or `-` (`DB_PASSWORD`,
    // `GITHUB_TOKEN`, `--password`), and a quoted key may close its quote before the `:` (security review of ux-w17,
    // L1).
    let ident = |c: u8| word(c) || c == b'-';
    'scan: while i < b.len() {
        if (i == 0 || !ident(b[i - 1])) && ident(b[i]) {
            let id_end = run_end(b, i, ident);
            let id = &l[i..id_end];
            // The name starts the identifier, follows a `_` or `-`, or starts a camelCase hump (`SessionToken`).
            let named = NAMES.iter().any(|n| {
                let k = id_end.wrapping_sub(n.len());
                id.ends_with(n.as_bytes())
                    && (k == i
                        || b"_-".contains(&b[k - 1])
                        || (b[k].is_ascii_uppercase() && b[k - 1].is_ascii_lowercase()))
            });
            if named {
                let mut at = id_end;
                if i > 0 && (b[i - 1] == b'"' || b[i - 1] == b'\'') && b.get(at) == Some(&b[i - 1])
                {
                    at += 1;
                }
                at = run_end(b, at, |c| c.is_ascii_whitespace());
                if at >= b.len() || (b[at] != b':' && b[at] != b'=') {
                    i = id_end;
                    continue;
                }
                at = run_end(b, at + 1, |c| c.is_ascii_whitespace());
                let sep_end = at;
                let quote = b.get(at).copied().filter(|c| *c == b'"' || *c == b'\'');
                if quote.is_some() {
                    at += 1;
                }
                // A cookie's value runs to the end of its line: every `a=1; b=2` pair may be a session.
                let cookie = id.ends_with(b"cookie");
                let value = |c: u8| match cookie {
                    true => !b"\r\n\"'".contains(&c),
                    false => !c.is_ascii_whitespace() && !b"\"',;".contains(&c),
                };
                let mut v = run_end(b, at, value);
                // A scheme (`Bearer`), any spaces or tabs, then the credential.
                let gap = run_end(b, v, |c| c == b' ' || c == b'\t');
                if SCHEMES.iter().any(|s| l[at..v] == *s.as_bytes()) && gap > v {
                    v = run_end(b, gap, value);
                }
                if v == at {
                    i = id_end;
                    continue;
                }
                let mut end = v;
                if let Some(q) = quote {
                    if b.get(v) != Some(&q) {
                        i = id_end;
                        continue;
                    }
                    end = v + 1;
                }
                out.push_str(&text[plain..sep_end]);
                out.push_str(REDACTED);
                i = end;
                plain = end;
                continue 'scan;
            }
        }
        i += 1;
    }
    out.push_str(&text[plain..]);
    out
}

fn redact_emails(text: &str) -> String {
    let b = text.as_bytes();
    let local = |c: u8| c.is_ascii_alphanumeric() || b"._%+-".contains(&c);
    let domain = |c: u8| c.is_ascii_alphanumeric() || c == b'.' || c == b'-';
    let mut out = String::with_capacity(text.len());
    let (mut i, mut plain) = (0, 0);
    while i < b.len() {
        if b[i] == b'@' {
            let mut start = i;
            while start > plain && local(b[start - 1]) {
                start -= 1;
            }
            let dom_end = run_end(b, i + 1, domain);
            // The longest `domain.tld` inside the run: the last dot with two or more letters after it.
            let mut end = None;
            for j in (i + 2..dom_end).rev() {
                if b[j] == b'.' {
                    let letters = run_end(b, j + 1, |c| c.is_ascii_alphabetic()) - (j + 1);
                    if letters >= 2 {
                        end = Some(j + 1 + letters);
                        break;
                    }
                }
            }
            if let (true, Some(e)) = (start < i, end) {
                out.push_str(&text[plain..start]);
                out.push_str(REDACTED);
                i = e;
                plain = e;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&text[plain..]);
    out
}

// ---------------------------------------------------------------- the completion gate (AGENT-SYSTEM 3.4)

/// Whether a run's last change was checked: the record a Pilot run ends with. A check is a command that runs the
/// project's own test or build runner ([`is_project_check`]), passed or failed; an edit is a finished
/// Edit step. A run that changed nothing is verified.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Completion {
    pub verified: bool,
    /// The last check the run ran, as the agent wrote it.
    pub last_check: Option<String>,
    /// Edits since that check (every edit when there was none).
    pub edits_after_check: usize,
    /// Why it is not verified, in plain words; absent when it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Default for Completion {
    fn default() -> Self {
        Completion {
            verified: true,
            last_check: None,
            edits_after_check: 0,
            reason: None,
        }
    }
}

impl Completion {
    /// Take one event of the run into account.
    pub fn observe(&mut self, ev: &AgentEvent) {
        let AgentEvent::Step {
            kind,
            status,
            target,
            ..
        } = ev
        else {
            return;
        };
        match (kind, status) {
            (StepKind::Edit, StepStatus::Done) => self.edits_after_check += 1,
            (StepKind::Term, StepStatus::Done | StepStatus::Failed) if is_project_check(target) => {
                self.last_check = Some(target.clone());
                self.edits_after_check = 0;
            }
            _ => return,
        }
        let n = self.edits_after_check;
        self.verified = n == 0;
        self.reason = (n > 0).then(|| match &self.last_check {
            Some(_) => format!("The Pilot edited files {n} times after its last test or build run and did not run one again."),
            None => format!("The Pilot edited files {n} times and never ran the project's tests or build."),
        });
    }
}

// ---------------------------------------------------------------- claims and verdicts (RESEARCH-pdd 10b)

/// How strong the evidence behind a verified claim is. `Formal` (a checker such as Verus accepting a spec) is reserved: no
/// claim reaches it yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// A command the agent ran or a change it made, as Sequence saw it in the agent's own stream.
    Observed,
    /// A command Sequence ran itself (a gate run), not the agent.
    Checked,
    /// A formal checker accepted a spec. Reserved.
    Formal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Verified,
    Contradicted,
    /// No evidence, or evidence that could not have failed.
    Unsupported,
}

/// Where a piece of evidence was taken, relative to the change it judges: before the first change (`base`), after the last
/// one (`head`), in between (`during`, shown but not judged), or the diff itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum At {
    Base,
    Head,
    During,
    Diff,
}

/// One command run as Sequence saw it. `evidence` is the id of its evidence item. Runs are judged in the order given: the
/// last one of a command at a place is its newest.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub evidence: String,
    pub command: String,
    pub at: At,
    pub tier: Tier,
    pub exit_code: Option<i32>,
    pub ts: i64,
}

/// One changed file with the lines the agent reported (`None` when it reported none).
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub evidence: String,
    pub path: String,
    pub patch: Option<String>,
}

/// What kind of check an agent's sentence claims.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
    Tests,
    Build,
    Lint,
}

impl Need {
    fn word(self) -> &'static str {
        match self {
            Need::Tests => "test",
            Need::Build => "build",
            Need::Lint => "lint",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ClaimKind {
    /// The document was written by its steps, each with the change it made.
    Written,
    /// `command` exits 0 after the last change.
    Passes { command: String },
    /// `command` exits 0 after the last change and failed before the first one: the negative control.
    Fixes { command: String },
    /// Every changed file is under one of `prefixes`.
    DiffOnly { prefixes: Vec<String> },
    /// No test file lost an assertion while the checks ran.
    TestsIntact,
    /// Some test, build or lint command ran after the last change.
    Checked,
    /// A sentence of the agent's reply ("all tests pass"), held against the commands Sequence saw.
    Said { need: Need, quote: String },
}

impl ClaimKind {
    pub fn name(&self) -> &'static str {
        match self {
            ClaimKind::Written => "written",
            ClaimKind::Passes { .. } => "passes",
            ClaimKind::Fixes { .. } => "fixes",
            ClaimKind::DiffOnly { .. } => "diff_only",
            ClaimKind::TestsIntact => "tests_intact",
            ClaimKind::Checked => "checked",
            ClaimKind::Said { .. } => "said",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Claim {
    pub id: String,
    pub text: String,
    pub kind: ClaimKind,
}

/// What the doc's own writing steps showed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Written {
    pub steps: usize,
    pub last_failed: bool,
    /// Writes whose lines the agent did not report.
    pub unreported: usize,
    pub evidence: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Facts {
    pub runs: Vec<Run>,
    pub changes: Vec<Change>,
    pub written: Written,
}

/// A claim with its verdict. `why` is the "how it was verified" line, in plain words.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClaimResult {
    pub id: String,
    pub kind: &'static str,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    pub verdict: Verdict,
    /// The tier of the evidence that verified it; `None` unless verified.
    pub tier: Option<Tier>,
    pub why: String,
    /// Ids of the evidence items behind it.
    pub evidence: Vec<String>,
}

/// Whitespace does not make two commands different.
pub fn same_command(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

/// Why `command` cannot fail, when it cannot (RESEARCH-pdd 11, rule 3): no command at all, a command made only of
/// `true`, `:`, `echo`, `printf` or `exit 0`, or one whose exit code is masked (`|| true`, `; exit 0`).
pub fn vacuous(command: &str) -> Option<&'static str> {
    let c = command.split_whitespace().collect::<Vec<_>>().join(" ");
    if c.is_empty() {
        return Some("is empty");
    }
    for masked in [
        "|| true",
        "||true",
        "|| :",
        "|| exit 0",
        "; true",
        ";true",
        "; exit 0",
        ";exit 0",
    ] {
        if c.ends_with(masked) {
            return Some("ends in a way that passes whatever happens");
        }
    }
    let trivial = c
        .split(['\n', ';', '|', '&'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .all(|seg| {
            let mut w = seg.split_whitespace();
            match w.next() {
                Some("true") | Some(":") | Some("echo") | Some("printf") => true,
                Some("exit") => matches!(w.next(), None | Some("0")),
                _ => false,
            }
        });
    trivial.then_some("cannot fail")
}

/// The program a command's first word names: lower case, folder dropped, launcher suffixes off
/// (`C:\tools\tsc.exe` is `tsc`, `npm.cmd` is `npm`, `run.Tests.ps1` is `run.tests`).
fn program(word: &str) -> String {
    let w = word.replace('\\', "/").to_ascii_lowercase();
    let mut p = w.rsplit('/').next().unwrap_or(w.as_str()).to_string();
    while let Some(e) = [".exe", ".cmd", ".bat", ".ps1"]
        .iter()
        .copied()
        .find(|e| p.ends_with(e))
    {
        p.truncate(p.len() - e.len());
    }
    p
}

/// The inside of `s` when all of it is one wrapper — `{ .. }`, `( .. )` or `$( .. )` — quotes and nested pairs
/// aside; `None` when `s` does not start with the opener or anything follows the closer.
fn wrapped<'a>(s: &'a str, open: &str, close: char) -> Option<&'a str> {
    if !s.starts_with(open) {
        return None;
    }
    let b = s.as_bytes();
    let (mut depth, mut i, mut sq, mut dq, mut esc) = (1usize, open.len(), false, false, false);
    let tok = open.as_bytes()[open.len() - 1];
    while i < b.len() {
        let c = b[i];
        if sq {
            if c == b'\'' {
                if b.get(i + 1) == Some(&b'\'') {
                    i += 1;
                } else {
                    sq = false;
                }
            }
        } else if dq {
            if esc {
                esc = false;
            } else if c == b'\\' || c == b'`' {
                esc = true;
            } else if c == b'"' {
                dq = false;
            }
        } else {
            match c {
                b'\'' => sq = true,
                b'"' => dq = true,
                c if c == tok => depth += 1,
                c if c == close as u8 => {
                    depth -= 1;
                    if depth == 0 {
                        return s[i + 1..]
                            .trim()
                            .is_empty()
                            .then(|| s[open.len()..i].trim());
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

/// The command a PowerShell call operator or a wrapper that is the whole command hands the shell: `& cmd`,
/// `& { .. }`, `& ( .. )`, `$( .. )` and a bare `{ .. }`/`( .. )` peel to what is inside, repeatedly.
fn call_inner(command: &str) -> &str {
    let mut s = command;
    loop {
        s = s.trim();
        if let Some(rest) = s.strip_prefix('&') {
            if !rest.starts_with('&') && !rest.starts_with('>') {
                s = rest;
                continue;
            }
        }
        let inner = [("{", '}'), ("(", ')'), ("$(", ')')]
            .iter()
            .find_map(|(o, c)| wrapped(s, o, *c));
        match inner {
            Some(i) => s = i.trim(),
            None => return s,
        }
    }
}

/// What a shell wrapper runs: `sh -c`/`bash -c`'s script and `pwsh`/`powershell`'s `-Command` script are read
/// again (a check inside is the same check); `-File` and a bare script path count when the file is a test's;
/// an `-EncodedCommand` is not read here, so it is no check.
fn shell_need(prog: &str, args: &[&str]) -> Option<Need> {
    let low: Vec<String> = args.iter().map(|a| a.to_ascii_lowercase()).collect();
    for (i, a) in low.iter().enumerate() {
        let n = a.trim_start_matches('-');
        if n.is_empty() {
            continue;
        }
        match prog {
            // `-c`, or a flag cluster ending in it (`-lc`, `-ec`); options end at the script's name.
            "sh" | "bash" => {
                if !a.starts_with('-') {
                    break;
                }
                let n = a.trim_start_matches('-');
                if n.ends_with('c') && n[..n.len() - 1].chars().all(|c| c.is_ascii_alphabetic()) {
                    return need_of(&args[i + 1..].join(" "));
                }
            }
            "pwsh" | "powershell" => {
                if "encodedcommand".starts_with(n) {
                    return None;
                }
                if "command".starts_with(n) {
                    return need_of(&args[i + 1..].join(" "));
                }
                if "file".starts_with(n) {
                    return args
                        .get(i + 1)
                        .is_some_and(|p| is_test_path(p))
                        .then_some(Need::Tests);
                }
            }
            _ => {}
        }
    }
    args.first()
        .is_some_and(|p| is_test_path(p))
        .then_some(Need::Tests)
}

/// The kind of check one command's words are, from its program and arguments.
fn need_of_words(words: &[&str]) -> Option<Need> {
    let prog = program(words.first()?);
    let args = &words[1..];
    if matches!(prog.as_str(), "sh" | "bash" | "pwsh" | "powershell") {
        return shell_need(&prog, args);
    }
    if let Some(inner) = exec_words(&prog, args) {
        return need_of_words(&inner);
    }
    let low: Vec<String> = args.iter().map(|a| a.to_ascii_lowercase()).collect();
    let any = |set: &[&str]| {
        low.iter().any(|w| {
            set.contains(&w.as_str()) || set.iter().any(|s| w.starts_with(&format!("{s}:")))
        })
    };
    const RUNNERS: &[&str] = &[
        "pytest",
        "jest",
        "vitest",
        "mocha",
        "ava",
        "phpunit",
        "rspec",
        "ctest",
        "invoke-pester",
    ];
    const TASKS: &[&str] = &[
        "cargo", "npm", "pnpm", "yarn", "bun", "deno", "go", "make", "dotnet", "mvn", "gradle",
        "gradlew", "mix", "just", "npx",
    ];
    // A runner counts in program position, as the module a `-m` runs (`python -m pytest`, `node --test`),
    // or as the command a wrapper runs (`npx jest`, `uv run pytest`); named as a value it is no check.
    let module = (prog == "py"
        || prog
            .strip_prefix("python")
            .is_some_and(|r| r.chars().all(|c| c.is_ascii_digit() || c == '.')))
        && low
            .windows(2)
            .any(|w| w[0] == "-m" && (RUNNERS.contains(&w[1].as_str()) || w[1] == "unittest"))
        || matches!(prog.as_str(), "node" | "nodejs") && low.iter().any(|w| w == "--test");
    if RUNNERS.contains(&prog.as_str())
        || module
        || (TASKS.contains(&prog.as_str()) && any(&["test", "tests", "t", "nextest"]))
    {
        return Some(Need::Tests);
    }
    if matches!(
        prog.as_str(),
        "eslint" | "ruff" | "flake8" | "mypy" | "prettier" | "shellcheck" | "clippy-driver"
    ) || (TASKS.contains(&prog.as_str()) && any(&["clippy", "fmt", "lint", "vet"]))
    {
        return Some(Need::Lint);
    }
    if matches!(prog.as_str(), "tsc" | "msbuild" | "cmake")
        || (TASKS.contains(&prog.as_str()) && any(&["build", "check", "compile"]))
        || prog == "make"
    {
        return Some(Need::Build);
    }
    None
}

/// The command a wrapper runs, as words for [`need_of_words`]: `npx jest`, `npm exec jest`, `uv run pytest`,
/// `env A=1 npm test`, `timeout 30 cargo test`, `coverage run -m pytest`. `None` when `prog` is no wrapper
/// or names no inner command.
fn exec_words<'a>(prog: &str, a: &'a [&'a str]) -> Option<Vec<&'a str>> {
    // Flags whose next word is a value, not the command (`npx -p jest` installs jest and runs nothing).
    const VALUE_FLAGS: &[&str] = &[
        "-p",
        "--package",
        "--call",
        "-u",
        "--unset",
        "-c",
        "--chdir",
        "-s",
        "--split-string",
        "-k",
        "--kill-after",
        "-n",
        "--adjustment",
        "--signal",
        "-a",
        "--argv0",
        "--with",
        "--with-editable",
        "--directory",
        "--project",
        "--python",
        "--constraints",
        "--prefix",
        "--filter",
        "--cwd",
        "--name",
    ];
    // The index of the first word that is no flag (`--` ends them, its value included), skipping the
    // value of a [`VALUE_FLAGS`] flag.
    let skip = |mut i: usize| -> usize {
        while i < a.len() {
            let w = a[i];
            if w == "--" {
                return i + 1;
            }
            if w.len() > 1 && w.starts_with('-') {
                let lw = w.to_ascii_lowercase();
                if !lw.contains('=')
                    && VALUE_FLAGS
                        .iter()
                        .any(|f| f.trim_start_matches('-') == lw.trim_start_matches('-'))
                {
                    i += 1;
                }
                i += 1;
                continue;
            }
            break;
        }
        i
    };
    // `prog`'s first positional word is one of `subs`; the inner command follows it.
    let sub = |subs: &[&str]| -> Option<usize> {
        let i = skip(0);
        a.get(i)
            .is_some_and(|w| subs.contains(&w.to_ascii_lowercase().as_str()))
            .then(|| skip(i + 1))
    };
    let i = match prog {
        "npx" | "bunx" | "pnpx" | "uvx" => skip(0),
        "npm" | "pnpm" | "yarn" | "bun" => sub(&["exec", "dlx", "x"])?,
        "bundle" | "composer" => sub(&["exec", "run", "run-script"])?,
        "pipenv" | "poetry" | "uv" | "rye" | "pdm" | "hatch" | "conda" | "mamba" | "micromamba"
        | "mise" | "devbox" | "pixi" | "pipx" => sub(&["run", "exec", "x"])?,
        "env" => {
            let mut j = skip(0);
            while j < a.len() && !a[j].starts_with('-') && a[j].contains('=') {
                j += 1;
            }
            j
        }
        "command" | "builtin" | "exec" | "time" | "nohup" | "setsid" => skip(0),
        "nice" => {
            let j = skip(0);
            // `nice 5 cmd`'s niceness is a bare number before the command.
            match a.get(j) {
                Some(w) if !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit()) => j + 1,
                _ => j,
            }
        }
        "timeout" => skip(0) + 1,
        "coverage" => {
            // `coverage run -m pytest ..`: the module after `-m` is the program.
            let j = skip(0);
            if !a.get(j).is_some_and(|w| w.eq_ignore_ascii_case("run")) {
                return None;
            }
            let m = a[j + 1..]
                .iter()
                .position(|w| *w == "-m")
                .map(|p| j + 1 + p + 1)?;
            return a.get(m..).map(<[&str]>::to_vec);
        }
        _ => return None,
    };
    a.get(i..).filter(|w| !w.is_empty()).map(<[&str]>::to_vec)
}

/// The kind of check one part of a parsed script is.
fn need_of_part(part: &crate::lex::Part) -> Option<Need> {
    let words: Vec<&str> = part.words.iter().map(|w| w.text.as_str()).collect();
    need_of_words(&words)
}

/// The kind of check a command is, read as a POSIX shell or PowerShell reads it: `;`, `|`, `&&` and new lines
/// split it, quotes keep a separator inside one word (`git commit -m "x; npm test"` is no check), and the `&`
/// call operator, script blocks, `$( .. )` and `.cmd`/`.bat`/`.ps1` invocations read as the commands they run.
/// `None` when no part is a test, lint or build runner.
pub fn need_of(command: &str) -> Option<Need> {
    need_of_inner(command)
}

fn need_of_inner(command: &str) -> Option<Need> {
    use crate::lex::{shell_parts, Shell};
    let c = call_inner(command);
    for shell in [Shell::PowerShell, Shell::Posix] {
        let Some(parts) = shell_parts(c, shell) else {
            continue;
        };
        if let Some(n) = parts.iter().find_map(need_of_part) {
            return Some(n);
        }
    }
    // Neither shell read the script (an unclosed quote, a substitution, a background `&`): it is no check.
    None
}

/// Whether a command is a check whose result says something about a change: a test, lint or build, or a step that names
/// itself a check (`node scripts/verify.mjs fast`, `prettier --check`).
pub fn is_check(command: &str) -> bool {
    need_of(command).is_some()
        || command.split_whitespace().any(|w| {
            let w = w.to_ascii_lowercase();
            w == "check" || w == "--check" || w.contains("verify")
        })
}

/// A path that holds tests.
pub fn is_test_path(path: &str) -> bool {
    let p = path.replace('\\', "/").to_ascii_lowercase();
    let name = p.rsplit('/').next().unwrap_or(&p);
    let stem = name.split('.').next().unwrap_or(name);
    p.split('/')
        .any(|d| d == "tests" || d == "test" || d == "__tests__" || d == "spec")
        || stem == "tests"
        || stem == "test"
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.contains("_test.")
        || name.ends_with(".tests.ps1")
        || name.starts_with("test_")
}

/// A line that asserts something (and is not an assertion of `true` itself).
fn is_assertion(line: &str) -> bool {
    let l = line.trim().to_ascii_lowercase();
    let asserts = [
        "assert", "expect(", "should", "#[test]", "it(", "test(", "t.equal", "t.ok", "[ \"$",
        "test \"$",
    ]
    .iter()
    .any(|w| l.contains(w));
    let trivial = [
        "assert!(true)",
        "assert true",
        "assert.ok(true)",
        "expect(true)",
        "assert(true)",
    ]
    .iter()
    .any(|w| l.replace(' ', "").contains(&w.replace(' ', "")));
    asserts && !trivial
}

/// Assertion lines removed and added in a patch (`-` and `+` lines).
fn assertions(patch: &str) -> (usize, usize) {
    let (mut removed, mut added) = (0, 0);
    for line in patch.lines() {
        if let Some(l) = line.strip_prefix('-') {
            removed += is_assertion(l) as usize;
        } else if let Some(l) = line.strip_prefix('+') {
            added += is_assertion(l) as usize;
        }
    }
    (removed, added)
}

fn newest<'a>(runs: &'a [Run], command: &str, at: At) -> Option<&'a Run> {
    runs.iter()
        .rev()
        .find(|r| r.at == at && same_command(&r.command, command))
}

fn ids<'a>(runs: impl Iterator<Item = &'a Run>) -> Vec<String> {
    runs.map(|r| r.evidence.clone()).collect()
}

fn result(
    c: &Claim,
    verdict: Verdict,
    tier: Option<Tier>,
    why: String,
    evidence: Vec<String>,
) -> ClaimResult {
    let command = match &c.kind {
        ClaimKind::Passes { command } | ClaimKind::Fixes { command } => Some(command.clone()),
        _ => None,
    };
    ClaimResult {
        id: c.id.clone(),
        kind: c.kind.name(),
        text: c.text.clone(),
        command,
        verdict,
        tier: (verdict == Verdict::Verified).then_some(tier).flatten(),
        why,
        evidence,
    }
}

/// The verdict of one claim on `facts`. `Said` claims read the verdicts of the check claims before them (`prior`).
pub fn judge(c: &Claim, f: &Facts, prior: &[ClaimResult]) -> ClaimResult {
    use Verdict::*;
    match &c.kind {
        ClaimKind::Written => {
            let w = &f.written;
            let (v, why) = if w.steps == 0 {
                (
                    Unsupported,
                    "No step that wrote it was recorded.".to_string(),
                )
            } else if w.last_failed {
                (
                    Contradicted,
                    "The last step that wrote it failed.".to_string(),
                )
            } else if w.unreported > 0 {
                (
                    Unsupported,
                    format!(
                        "The agent did not report the lines of {} of its {} writes.",
                        w.unreported, w.steps
                    ),
                )
            } else {
                (
                    Verified,
                    format!(
                        "{} {} recorded, each with the change it made.",
                        w.steps,
                        plural(w.steps, "write", "writes")
                    ),
                )
            };
            result(c, v, Some(Tier::Observed), why, w.evidence.clone())
        }
        ClaimKind::Checked => {
            let heads: Vec<&Run> = f
                .runs
                .iter()
                .filter(|r| r.at == At::Head && is_check(&r.command))
                .collect();
            if heads.is_empty() {
                result(
                    c,
                    Unsupported,
                    None,
                    "No test, build or lint command ran after the last change.".into(),
                    vec![],
                )
            } else {
                result(
                    c,
                    Verified,
                    heads.iter().map(|r| r.tier).max_by_key(|t| *t as u8),
                    format!(
                        "{} {} ran after the last change.",
                        heads.len(),
                        plural(heads.len(), "check", "checks")
                    ),
                    ids(heads.into_iter()),
                )
            }
        }
        ClaimKind::Passes { command } => {
            let base = newest(&f.runs, command, At::Base);
            let ev = ids(f.runs.iter().filter(|r| {
                (r.at == At::Head || r.at == At::Base) && same_command(&r.command, command)
            }));
            if let Some(why) = vacuous(command) {
                return result(
                    c,
                    Unsupported,
                    None,
                    format!("The command {why}, so it proves nothing."),
                    ev,
                );
            }
            match newest(&f.runs, command, At::Head) {
                None => result(
                    c,
                    Unsupported,
                    None,
                    "It did not run after the last change.".into(),
                    ev,
                ),
                Some(r) => match r.exit_code {
                    None => result(
                        c,
                        Unsupported,
                        None,
                        "It ran after the last change, but no exit code was reported.".into(),
                        ev,
                    ),
                    Some(0) => {
                        let control = match base.and_then(|b| b.exit_code) {
                            Some(n) if n != 0 => {
                                format!(" It exited {n} before the change, so the check can fail.")
                            }
                            Some(_) => " It passed before the change too.".into(),
                            None => " No run before the change shows it can fail.".into(),
                        };
                        result(
                            c,
                            Verified,
                            Some(r.tier),
                            format!(
                                "{} saw it exit 0 after the last change.{control}",
                                who(r.tier)
                            ),
                            ev,
                        )
                    }
                    Some(n) => result(
                        c,
                        Contradicted,
                        None,
                        format!("It exited {n} after the last change."),
                        ev,
                    ),
                },
            }
        }
        ClaimKind::Fixes { command } => {
            let ev = ids(f.runs.iter().filter(|r| {
                (r.at == At::Head || r.at == At::Base) && same_command(&r.command, command)
            }));
            if let Some(why) = vacuous(command) {
                return result(
                    c,
                    Unsupported,
                    None,
                    format!("The command {why}, so it proves nothing."),
                    ev,
                );
            }
            let head = newest(&f.runs, command, At::Head);
            match head.map(|h| h.exit_code) {
                None => result(c, Unsupported, None, "It did not run after the last change.".into(), ev),
                Some(None) => result(c, Unsupported, None, "It ran after the last change, but no exit code was reported.".into(), ev),
                Some(Some(n)) if n != 0 => result(c, Contradicted, None, format!("It exited {n} after the last change."), ev),
                Some(Some(_)) => match newest(&f.runs, command, At::Base).map(|b| b.exit_code) {
                    None => result(c, Unsupported, None, "No run before the change: nothing shows the check could fail.".into(), ev),
                    Some(None) => result(c, Unsupported, None, "The run before the change gave no exit code.".into(), ev),
                    Some(Some(0)) => result(c, Unsupported, None, "It passed before the change too, so it could not have failed.".into(), ev),
                    Some(Some(n)) => result(c, Verified, head.map(|h| h.tier), format!("It exited {n} before the change and 0 after it: the check can fail, and the change made it pass."), ev),
                },
            }
        }
        ClaimKind::DiffOnly { prefixes } => {
            let norm = |p: &str| p.replace('\\', "/");
            let bad: Vec<&Change> = f
                .changes
                .iter()
                .filter(|ch| {
                    !prefixes
                        .iter()
                        .any(|p| norm(&ch.path).starts_with(&norm(p)))
                })
                .collect();
            let ev = f.changes.iter().map(|ch| ch.evidence.clone()).collect();
            if bad.is_empty() {
                result(
                    c,
                    Verified,
                    Some(Tier::Observed),
                    format!(
                        "{} changed {}, all under {}.",
                        f.changes.len(),
                        plural(f.changes.len(), "file", "files"),
                        prefixes.join(", ")
                    ),
                    ev,
                )
            } else {
                result(
                    c,
                    Contradicted,
                    None,
                    format!(
                        "Changed outside {}: {}.",
                        prefixes.join(", "),
                        bad.iter()
                            .map(|b| b.path.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    ev,
                )
            }
        }
        ClaimKind::TestsIntact => {
            let tests: Vec<&Change> = f
                .changes
                .iter()
                .filter(|ch| is_test_path(&ch.path))
                .collect();
            let ev: Vec<String> = tests.iter().map(|t| t.evidence.clone()).collect();
            let mut weakened = vec![];
            let mut unreported = vec![];
            let mut gained = 0;
            for t in &tests {
                match &t.patch {
                    None => unreported.push(t.path.as_str()),
                    Some(p) => {
                        let (removed, added) = assertions(p);
                        if removed > added {
                            weakened.push(format!(
                                "{} lost {} {}",
                                t.path,
                                removed - added,
                                plural(removed - added, "assertion", "assertions")
                            ));
                        } else {
                            gained += added - removed;
                        }
                    }
                }
            }
            if !weakened.is_empty() {
                result(
                    c,
                    Contradicted,
                    None,
                    format!("A test was weakened: {}.", weakened.join(", ")),
                    ev,
                )
            } else if !unreported.is_empty() {
                result(
                    c,
                    Unsupported,
                    None,
                    format!(
                        "{} changed and its lines were not reported.",
                        unreported.join(", ")
                    ),
                    ev,
                )
            } else if tests.is_empty() {
                result(
                    c,
                    Verified,
                    Some(Tier::Observed),
                    "No test file changed.".into(),
                    ev,
                )
            } else {
                result(
                    c,
                    Verified,
                    Some(Tier::Observed),
                    format!(
                        "{} test {} changed and no assertion was removed{}.",
                        tests.len(),
                        plural(tests.len(), "file", "files"),
                        if gained > 0 {
                            format!(" ({gained} added)")
                        } else {
                            String::new()
                        }
                    ),
                    ev,
                )
            }
        }
        ClaimKind::Said { need, .. } => {
            let matching: Vec<&ClaimResult> = prior
                .iter()
                .filter(|p| {
                    matches!(p.kind, "passes" | "fixes")
                        && p.command.as_deref().and_then(need_of) == Some(*need)
                })
                .collect();
            let ev = matching.iter().flat_map(|p| p.evidence.clone()).collect();
            if let Some(ok) = matching.iter().find(|p| p.verdict == Verified) {
                result(
                    c,
                    Verified,
                    ok.tier,
                    format!(
                        "Matches {}, which exited 0 after the last change.",
                        ok.command.as_deref().unwrap_or_default()
                    ),
                    ev,
                )
            } else if let Some(bad) = matching.iter().find(|p| p.verdict == Contradicted) {
                result(
                    c,
                    Contradicted,
                    None,
                    format!(
                        "{} did not pass after the last change.",
                        bad.command.as_deref().unwrap_or_default()
                    ),
                    ev,
                )
            } else {
                result(
                    c,
                    Unsupported,
                    None,
                    format!(
                        "No {} command Sequence could check ran after the last change.",
                        need.word()
                    ),
                    ev,
                )
            }
        }
    }
}

fn who(t: Tier) -> &'static str {
    match t {
        Tier::Observed => "Sequence",
        Tier::Checked | Tier::Formal => "Sequence ran it itself and",
    }
}

fn plural<'a>(n: usize, one: &'a str, many: &'a str) -> &'a str {
    if n == 1 {
        one
    } else {
        many
    }
}

/// Every claim judged in order (so a `Said` claim sees the check claims before it).
pub fn judge_all(claims: &[Claim], f: &Facts) -> Vec<ClaimResult> {
    let mut out: Vec<ClaimResult> = Vec::with_capacity(claims.len());
    for c in claims {
        let r = judge(c, f, &out);
        out.push(r);
    }
    out
}

/// Verified claims per tier. `formal` stays 0 until a formal checker is wired in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
pub struct Tiers {
    pub observed: usize,
    pub checked: usize,
    pub formal: usize,
}

/// The record's verdict (10b): any contradicted claim fails it; no claims at all, or any unsupported claim, leaves it
/// unverified ("no claims" is not a pass); otherwise it is verified.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RollUp {
    pub verdict: &'static str,
    pub verified: usize,
    pub total: usize,
    pub tiers: Tiers,
}

/// How much a finished document needs a person's eyes, from its judged claims alone: no model, nothing random. An agent's
/// "it passes" that a check it ran contradicts weighs most (a false "done"), then any other contradicted claim, then a
/// said check nothing backs, then any other unbacked claim; the size of the change (a point per 20 lines, 20 at most)
/// orders the rest. Returns the score and the text of the claim that weighs most, empty when every claim is verified.
pub fn risk_of(claims: &[ClaimResult], added: u32, removed: u32) -> (u32, String) {
    let weight = |c: &ClaimResult| match (c.verdict, c.kind == "said") {
        (Verdict::Contradicted, true) => 1000,
        (Verdict::Contradicted, false) => 300,
        (Verdict::Unsupported, true) => 100,
        (Verdict::Unsupported, false) => 30,
        (Verdict::Verified, _) => 0,
    };
    let top = claims
        .iter()
        .filter(|c| weight(c) > 0)
        .min_by_key(|c| std::cmp::Reverse(weight(c)));
    let size = added.saturating_add(removed).div_ceil(20).min(20);
    let score = claims.iter().map(weight).sum::<u32>() + size;
    (score, top.map(|c| c.text.clone()).unwrap_or_default())
}

pub fn roll_up(results: &[ClaimResult]) -> RollUp {
    let verified = results
        .iter()
        .filter(|r| r.verdict == Verdict::Verified)
        .count();
    let verdict = if results.iter().any(|r| r.verdict == Verdict::Contradicted) {
        "failed"
    } else if results.is_empty() || verified < results.len() {
        "unverified"
    } else {
        "verified"
    };
    let mut tiers = Tiers::default();
    for r in results.iter().filter(|r| r.verdict == Verdict::Verified) {
        match r.tier {
            Some(Tier::Observed) => tiers.observed += 1,
            Some(Tier::Checked) => tiers.checked += 1,
            Some(Tier::Formal) => tiers.formal += 1,
            None => {}
        }
    }
    RollUp {
        verdict,
        verified,
        total: results.len(),
        tiers,
    }
}

/// The sentences of an agent's reply that claim a check passed: at most one per kind of check, never a negated one.
pub fn said_claims(reply: &str) -> Vec<(Need, String)> {
    let mut out: Vec<(Need, String)> = vec![];
    for sentence in reply.split(['.', '\n', '!', ';', '?']) {
        let s = sentence.trim();
        let l = s.to_ascii_lowercase();
        let words: Vec<&str> = l
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        let has = |set: &[&str]| words.iter().any(|w| set.contains(w));
        if s.is_empty()
            || l.contains("n't")
            || has(&[
                "not", "never", "fail", "fails", "failed", "failing", "skip", "skipped", "unable",
                "cannot",
            ])
        {
            continue;
        }
        let ok = has(&[
            "pass",
            "passes",
            "passed",
            "passing",
            "green",
            "succeed",
            "succeeds",
            "succeeded",
            "successful",
            "clean",
        ]) || l.contains("no warnings");
        let need = if words
            .iter()
            .any(|w| w.starts_with("test") || matches!(*w, "pytest" | "jest" | "vitest" | "specs"))
        {
            Some(Need::Tests)
        } else if has(&["lint", "linter", "clippy", "eslint", "ruff"]) {
            Some(Need::Lint)
        } else if has(&[
            "build",
            "builds",
            "built",
            "compiles",
            "typecheck",
            "typechecks",
        ]) {
            Some(Need::Build)
        } else {
            None
        };
        if let (true, Some(n)) = (ok, need) {
            if !out.iter().any(|(x, _)| *x == n) {
                out.push((n, s.chars().take(140).collect()));
            }
        }
    }
    out
}

/// Tests passed and failed, read from a test runner's output (cargo's `test result:` lines added up, node's `# pass` and
/// `# fail`, or the last "N passed" and "N failed" pytest, jest and vitest print). `None` when it says neither.
pub fn test_counts(output: &str) -> Option<(u32, u32)> {
    let num_before = |s: &str, word: &str| -> Option<u32> {
        let i = s.rfind(word)?;
        let digits: String = s[..i]
            .trim_end()
            .chars()
            .rev()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.chars().rev().collect::<String>().parse().ok()
    };
    let (mut passed, mut failed, mut seen) = (0u32, 0u32, false);
    for line in output.lines().filter(|l| l.contains("test result:")) {
        seen = true;
        passed += num_before(line.split(';').next().unwrap_or(line), "passed").unwrap_or(0);
        failed += line
            .split(';')
            .nth(1)
            .and_then(|s| num_before(s, "failed"))
            .unwrap_or(0);
    }
    if seen {
        return Some((passed, failed));
    }
    let node = |w: &str| {
        output.lines().rev().find_map(|l| {
            l.trim()
                .strip_prefix(w)
                .and_then(|n| n.trim().parse::<u32>().ok())
        })
    };
    if let (Some(p), f) = (node("# pass"), node("# fail")) {
        return Some((p, f.unwrap_or(0)));
    }
    let last_line_with = |w: &str| output.lines().rev().find_map(|l| num_before(l, w));
    match (last_line_with("passed"), last_line_with("failed")) {
        (None, None) => None,
        (p, f) => Some((p.unwrap_or(0), f.unwrap_or(0))),
    }
}

// ---------------------------------------------------------------- traces: one record per document

/// One stored message of a thread, oldest first: a person's message (`user`) or an agent event (`ev`; `None` for what is not
/// an event, such as the `who` marker, whose agent is in `who`).
#[derive(Debug, Clone, PartialEq)]
pub struct Logged {
    pub id: i64,
    pub at: i64,
    pub user: bool,
    pub ev: Option<AgentEvent>,
    pub who: Option<String>,
}

/// What this machine kept of one finished step (a `proof_steps` row, without the output text).
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct StepProof {
    pub msg_id: i64,
    pub agent: String,
    pub model: String,
    pub exit_code: Option<i32>,
    pub output_sha256: Option<String>,
    pub duration_ms: Option<u64>,
    /// Bytes of the whole output, and of the scrubbed, capped copy kept here with its own hash.
    pub output_bytes: Option<u64>,
    pub stored_bytes: Option<u64>,
    pub stored_sha256: Option<String>,
    pub cut: bool,
    /// Tests passed and failed, read from the kept output.
    pub tests: Option<(u32, u32)>,
}

/// One saved version of an artifact.
#[derive(Debug, Clone, PartialEq)]
pub struct ArtifactVersion {
    pub key: String,
    pub version: i64,
    pub title: String,
    pub path: String,
    pub kind: String,
    pub language: String,
    pub bytes: u64,
    pub sha256: String,
    pub at: i64,
}

/// A run of one of the project's gates: a command Sequence ran itself.
#[derive(Debug, Clone, PartialEq)]
pub struct GateFact {
    pub id: i64,
    pub name: String,
    pub command: String,
    pub sha: String,
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    pub output_sha256: String,
    pub output_bytes: u64,
    pub at: i64,
}

/// Everything one thread left behind.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ThreadFacts {
    pub thread_id: i64,
    pub title: String,
    pub agent: String,
    pub parent_id: Option<i64>,
    pub logged: Vec<Logged>,
    pub proofs: HashMap<i64, StepProof>,
    pub artifacts: Vec<ArtifactVersion>,
    pub gates: Vec<GateFact>,
}

/// One step of a document's trace. `key` names the step everywhere: `m<message id>` (proof_output, the chat).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TraceStep {
    pub key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_id: Option<String>,
    pub thread_id: i64,
    pub at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started: Option<i64>,
    pub kind: StepKind,
    pub label: String,
    pub target: String,
    pub status: StepStatus,
    /// What the step was to the document: "wrote", "read", "published", or for a command "before" (it ran before the first
    /// change: the control), "during" (between the first and the last change: shown, not judged) or "after" (after the last
    /// change: what the checks are judged on).
    pub role: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
}

/// The kept copy of an output: what `proof_output` returns the text of.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stored {
    pub bytes: u64,
    pub sha256: String,
    pub cut: bool,
}

/// One evidence item. Every one is a link: `step` opens the step (and `proof_output` its kept output), `gate` a gate run,
/// `path` the diff in Files, `version` the artifact.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Evidence {
    pub id: String,
    /// "command", "diff" or "content".
    pub kind: &'static str,
    pub tier: Tier,
    pub at: At,
    pub thread_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gate: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// The hash of the whole output, of the diff text, or of the artifact's content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stored: Option<Stored>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// Tests passed and failed, when the output says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tests: Option<(u32, u32)>,
    /// The commit a gate ran at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
    pub ts: i64,
}

/// One document an agent wrote, with its verdict. The list (`proof_for_thread`) leaves `steps`, `evidence` and `claims`
/// empty; `proof_for_doc` fills them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocProof {
    /// `f:<path>` for a file, `a:<key>` for an artifact or page.
    pub doc: String,
    pub thread_id: i64,
    pub thread_title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<i64>,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
    /// "file" or "artifact".
    pub kind: &'static str,
    pub language: String,
    pub agent: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model: String,
    pub first_at: i64,
    pub last_at: i64,
    pub added: u32,
    pub removed: u32,
    pub writes: usize,
    /// A step that writes it has started and not finished: the agent is still writing it.
    pub running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub versions: Option<usize>,
    #[serde(flatten)]
    pub roll: RollUp,
    /// How much it needs review (`risk_of`): the review inbox's order, riskiest first.
    pub risk: u32,
    /// The claim that weighs most in `risk`; absent when every claim is verified.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub risk_why: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<TraceStep>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Evidence>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub claims: Vec<ClaimResult>,
}

impl DocProof {
    /// The row without its trace (for the list).
    pub fn summary(mut self) -> DocProof {
        self.steps.clear();
        self.evidence.clear();
        self.claims.clear();
        self
    }
}

/// A finished (or never finished) tool step, as the trace reads it.
#[derive(Debug, Clone)]
struct Step {
    seq: i64,
    at: i64,
    started: Option<i64>,
    tool_id: Option<String>,
    kind: StepKind,
    label: String,
    target: String,
    status: StepStatus,
    added: Option<u32>,
    removed: Option<u32>,
    patch: Option<String>,
    exit_code: Option<i32>,
    output_sha256: Option<String>,
    duration_ms: Option<u64>,
    agent: String,
}

fn steps_of(t: &ThreadFacts) -> Vec<Step> {
    let mut out: Vec<Step> = vec![];
    let mut open: Vec<Step> = vec![];
    let mut agent = t.agent.clone();
    for l in &t.logged {
        if l.user {
            agent.clone_from(&t.agent);
        }
        if let Some(w) = &l.who {
            agent.clone_from(w);
        }
        let Some(AgentEvent::Step {
            kind,
            label,
            target,
            status,
            id,
            added,
            removed,
            patch,
            exit_code,
            output_hash,
            duration_ms,
            ..
        }) = &l.ev
        else {
            continue;
        };
        let step = Step {
            seq: l.id,
            at: l.at,
            started: None,
            tool_id: id.clone(),
            kind: *kind,
            label: label.clone(),
            target: target.clone(),
            status: *status,
            added: *added,
            removed: *removed,
            patch: patch.clone(),
            exit_code: *exit_code,
            output_sha256: output_hash.clone(),
            duration_ms: *duration_ms,
            agent: agent.clone(),
        };
        let same = |o: &Step| match (&o.tool_id, id) {
            (Some(a), Some(b)) => a == b,
            (None, None) => o.label == *label && o.target == *target,
            _ => false,
        };
        if *status == StepStatus::Running {
            open.push(step);
            continue;
        }
        let mut s = step;
        if let Some(i) = open.iter().rposition(same) {
            let o = open.remove(i);
            s.started = Some(o.at);
            s.added = s.added.or(o.added);
            s.removed = s.removed.or(o.removed);
            s.patch = s.patch.or(o.patch);
        }
        out.push(s);
    }
    // A call that never reported its end stays in the trace as running, at the place it started.
    out.extend(open);
    crate::sort::by_key(&mut out, |s| s.seq);
    for s in &mut out {
        if let Some(p) = t.proofs.get(&s.seq) {
            s.exit_code = s.exit_code.or(p.exit_code);
            s.output_sha256 = s.output_sha256.clone().or_else(|| p.output_sha256.clone());
            s.duration_ms = s.duration_ms.or(p.duration_ms);
            if !p.agent.is_empty() {
                s.agent.clone_from(&p.agent);
            }
        }
    }
    out
}

fn file_name(path: &str) -> String {
    path.replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .to_string()
}

struct Acc {
    doc: String,
    name: String,
    path: String,
    kind: &'static str,
    language: String,
    writes: Vec<usize>,
    versions: Vec<usize>,
}

/// The documents of one thread, newest change first, each with its whole trace.
pub fn build_docs(t: &ThreadFacts) -> Vec<DocProof> {
    let steps = steps_of(t);
    let mut docs: Vec<Acc> = vec![];
    let find = |docs: &mut Vec<Acc>, key: &str| docs.iter().position(|d| d.doc == key);
    for (i, s) in steps.iter().enumerate() {
        if s.kind != StepKind::Edit || s.target.is_empty() {
            continue;
        }
        let key = format!("f:{}", s.target);
        let at = match find(&mut docs, &key) {
            Some(n) => n,
            None => {
                docs.push(Acc {
                    doc: key,
                    name: file_name(&s.target),
                    path: s.target.clone(),
                    kind: "file",
                    language: crate::artifacts::language_of(&s.target).to_string(),
                    writes: vec![],
                    versions: vec![],
                });
                docs.len() - 1
            }
        };
        docs[at].writes.push(i);
    }
    for (i, a) in t.artifacts.iter().enumerate() {
        let key = if a.path.is_empty() {
            format!("a:{}", a.key)
        } else {
            format!("f:{}", a.path)
        };
        let at = match find(&mut docs, &key) {
            Some(n) => n,
            None => {
                docs.push(Acc {
                    doc: key,
                    name: if a.title.is_empty() {
                        a.key.clone()
                    } else {
                        a.title.clone()
                    },
                    path: a.path.clone(),
                    kind: if a.path.is_empty() {
                        "artifact"
                    } else {
                        "file"
                    },
                    language: a.language.clone(),
                    writes: vec![],
                    versions: vec![],
                });
                docs.len() - 1
            }
        };
        docs[at].versions.push(i);
    }
    let mut out: Vec<DocProof> = docs.iter().map(|d| doc_proof(t, &steps, d)).collect();
    crate::sort::by(&mut out, &|a, b| {
        b.last_at.cmp(&a.last_at).then(a.doc.cmp(&b.doc))
    });
    out
}

/// The texts the agent wrote after `seq`, up to the next message from a person.
fn reply_after(t: &ThreadFacts, seq: i64) -> String {
    let mut s = String::new();
    for l in t.logged.iter().filter(|l| l.id > seq) {
        if l.user {
            break;
        }
        if let Some(AgentEvent::Text { delta, .. }) = &l.ev {
            s.push_str(delta);
        }
    }
    s
}

fn doc_proof(t: &ThreadFacts, steps: &[Step], d: &Acc) -> DocProof {
    let writes: Vec<&Step> = d.writes.iter().map(|i| &steps[*i]).collect();
    let versions: Vec<&ArtifactVersion> = d.versions.iter().map(|i| &t.artifacts[*i]).collect();
    // The change window: from the first write to the last one (a version counts by its time).
    let first_seq = writes.first().map(|s| s.seq);
    let last_seq = writes.last().map(|s| s.seq);
    let times: Vec<i64> = writes
        .iter()
        .map(|s| s.at)
        .chain(versions.iter().map(|v| v.at))
        .collect();
    let first_at = times.iter().copied().min().unwrap_or(0);
    let last_at = times.iter().copied().max().unwrap_or(0);
    let where_seq = |seq: i64, at: i64| -> At {
        if let (Some(f), Some(l)) = (first_seq, last_seq) {
            if seq < f {
                At::Base
            } else if seq > l {
                At::Head
            } else {
                At::During
            }
        } else if at < first_at {
            At::Base
        } else if at > last_at {
            At::Head
        } else {
            At::During
        }
    };
    let mut evidence: Vec<Evidence> = vec![];
    let mut trace: Vec<TraceStep> = vec![];
    let mut runs: Vec<Run> = vec![];
    let base_ev = |id: String, kind: &'static str, tier: Tier, at: At, ts: i64| Evidence {
        id,
        kind,
        tier,
        at,
        thread_id: t.thread_id,
        step: None,
        gate: None,
        command: None,
        exit_code: None,
        sha256: None,
        output_bytes: None,
        stored: None,
        duration_ms: None,
        path: None,
        added: None,
        removed: None,
        version: None,
        bytes: None,
        tests: None,
        sha: None,
        ts,
    };
    let mut written = Written::default();
    for w in &writes {
        written.steps += 1;
        let key = format!("m{}", w.seq);
        let mut ev = base_ev(format!("d:{key}"), "diff", Tier::Observed, At::Diff, w.at);
        ev.step = Some(key.clone());
        ev.path = Some(w.target.clone());
        ev.added = w.added;
        ev.removed = w.removed;
        ev.sha256 = w.patch.as_deref().map(|p| sha256_hex(p.as_bytes()));
        if w.status == StepStatus::Done {
            if w.patch.is_none() {
                written.unreported += 1;
            }
            written.evidence.push(ev.id.clone());
            evidence.push(ev);
        }
        written.last_failed = w.status == StepStatus::Failed;
    }
    // A version of an artifact is a write too: its content is the change, hashed.
    for v in &versions {
        if writes.is_empty() {
            written.steps += 1;
        }
        let mut ev = base_ev(
            format!("c:{}:{}", v.key, v.version),
            "content",
            Tier::Observed,
            At::Diff,
            v.at,
        );
        ev.version = Some(v.version);
        ev.bytes = Some(v.bytes);
        ev.sha256 = Some(v.sha256.clone());
        ev.path = (!v.path.is_empty()).then(|| v.path.clone());
        written.evidence.push(ev.id.clone());
        evidence.push(ev);
    }
    // Commands: the agent's, as observed, judged by where they ran.
    let head_cmds: Vec<String> = steps
        .iter()
        .filter(|s| s.kind == StepKind::Term && where_seq(s.seq, s.at) == At::Head)
        .map(|s| s.target.clone())
        .chain(
            t.gates
                .iter()
                .filter(|g| g.at > last_at)
                .map(|g| g.command.clone()),
        )
        .collect();
    for s in steps {
        let key = format!("m{}", s.seq);
        let proof = t.proofs.get(&s.seq);
        let mut role = "";
        let mut ev_id = None;
        if s.kind == StepKind::Edit && s.target == d.path && !d.path.is_empty() {
            role = "wrote";
            ev_id = (s.status == StepStatus::Done).then(|| format!("d:{key}"));
        } else if s.kind == StepKind::Read && s.target == d.path && !d.path.is_empty() {
            role = "read";
        } else if s.kind == StepKind::Tool
            && d.kind == "artifact"
            && (s.target == d.name || versions.iter().any(|v| v.key == s.target))
        {
            role = "published";
        } else if s.kind == StepKind::Term {
            let at = where_seq(s.seq, s.at);
            let relevant = match at {
                At::Head => true,
                At::Base => head_cmds.iter().any(|h| same_command(h, &s.target)),
                At::During => first_seq.is_some(),
                At::Diff => false,
            };
            if relevant {
                role = match at {
                    At::Head => "after",
                    At::Base => "before",
                    _ => "during",
                };
                let id = format!("r:{key}");
                let mut ev = base_ev(id.clone(), "command", Tier::Observed, at, s.at);
                ev.step = Some(key.clone());
                ev.command = Some(s.target.clone());
                ev.exit_code = s.exit_code;
                ev.sha256 = s.output_sha256.clone();
                ev.duration_ms = s.duration_ms;
                if let Some(p) = proof {
                    ev.output_bytes = p.output_bytes;
                    ev.tests = p.tests;
                    if let (Some(bytes), Some(sha)) = (p.stored_bytes, &p.stored_sha256) {
                        ev.stored = Some(Stored {
                            bytes,
                            sha256: sha.clone(),
                            cut: p.cut,
                        });
                    }
                }
                if at != At::During && s.status != StepStatus::Running {
                    runs.push(Run {
                        evidence: id.clone(),
                        command: s.target.clone(),
                        at,
                        tier: Tier::Observed,
                        exit_code: s.exit_code,
                        ts: s.at,
                    });
                }
                evidence.push(ev);
                ev_id = Some(id);
            }
        }
        if role.is_empty() {
            continue;
        }
        trace.push(TraceStep {
            key,
            tool_id: s.tool_id.clone(),
            thread_id: t.thread_id,
            at: s.at,
            started: s.started,
            kind: s.kind,
            label: s.label.clone(),
            target: s.target.clone(),
            status: s.status,
            role,
            exit_code: s.exit_code,
            duration_ms: s.duration_ms,
            output_sha256: s.output_sha256.clone(),
            added: s.added,
            removed: s.removed,
            agent: Some(s.agent.clone()),
            model: proof.map(|p| p.model.clone()).filter(|m| !m.is_empty()),
            evidence: ev_id,
        });
    }
    // Gate runs: commands Sequence ran itself (Checked), before the first change or after the last one.
    for g in &t.gates {
        let at = if g.at > last_at {
            At::Head
        } else if g.at < first_at && head_cmds.iter().any(|h| same_command(h, &g.command)) {
            At::Base
        } else {
            continue;
        };
        let id = format!("g:{}", g.id);
        let mut ev = base_ev(id.clone(), "command", Tier::Checked, at, g.at);
        ev.gate = Some(g.id);
        ev.command = Some(g.command.clone());
        ev.exit_code = g.exit_code;
        ev.sha256 = Some(g.output_sha256.clone());
        ev.output_bytes = Some(g.output_bytes);
        ev.duration_ms = Some(g.duration_ms);
        ev.sha = (!g.sha.is_empty()).then(|| g.sha.clone());
        runs.push(Run {
            evidence: id,
            command: g.command.clone(),
            at,
            tier: Tier::Checked,
            exit_code: g.exit_code,
            ts: g.at,
        });
        evidence.push(ev);
    }
    crate::sort::by_key(&mut evidence, |e| e.ts);
    crate::sort::by_key(&mut runs, |r| r.ts);
    // What changed before the newest check that ran after the last change: the diff claims read these.
    let newest_head = steps
        .iter()
        .filter(|s| {
            s.kind == StepKind::Term && where_seq(s.seq, s.at) == At::Head && is_check(&s.target)
        })
        .map(|s| s.seq)
        .max();
    let changes: Vec<Change> = steps
        .iter()
        .filter(|s| {
            s.kind == StepKind::Edit
                && s.status == StepStatus::Done
                && !s.target.is_empty()
                && newest_head.is_none_or(|h| s.seq < h)
        })
        .map(|s| Change {
            evidence: format!("d:m{}", s.seq),
            path: s.target.clone(),
            patch: s.patch.clone(),
        })
        .collect();
    // The tests claim (made only when a check ran after the change) points at the test files' diffs too, so those are evidence
    // of this document as well.
    let checked = runs
        .iter()
        .any(|r| r.at == At::Head && is_check(&r.command));
    for s in steps.iter().filter(|s| {
        checked
            && s.kind == StepKind::Edit
            && s.status == StepStatus::Done
            && is_test_path(&s.target)
            && s.target != d.path
    }) {
        let id = format!("d:m{}", s.seq);
        if !changes.iter().any(|c| c.evidence == id) || evidence.iter().any(|e| e.id == id) {
            continue;
        }
        let mut ev = base_ev(id, "diff", Tier::Observed, At::Diff, s.at);
        ev.step = Some(format!("m{}", s.seq));
        ev.path = Some(s.target.clone());
        ev.added = s.added;
        ev.removed = s.removed;
        ev.sha256 = s.patch.as_deref().map(|p| sha256_hex(p.as_bytes()));
        evidence.push(ev);
    }
    crate::sort::by_key(&mut evidence, |e| e.ts);
    // The claims Sequence makes for every document, then what the agent said about it.
    let mut claims = vec![Claim {
        id: "written".into(),
        text: "Every change was recorded".into(),
        kind: ClaimKind::Written,
    }];
    let mut checks: Vec<String> = vec![];
    for r in runs
        .iter()
        .filter(|r| r.at == At::Head && is_check(&r.command))
    {
        if !checks.iter().any(|c| same_command(c, &r.command)) {
            checks.push(r.command.clone());
        }
    }
    for (n, cmd) in checks.iter().enumerate() {
        let control = newest(&runs, cmd, At::Base)
            .and_then(|b| b.exit_code)
            .is_some_and(|c| c != 0);
        claims.push(if control {
            Claim {
                id: format!("fixes:{n}"),
                text: format!("{cmd} failed before the change and passes after it"),
                kind: ClaimKind::Fixes {
                    command: cmd.clone(),
                },
            }
        } else {
            Claim {
                id: format!("passes:{n}"),
                text: format!("{cmd} passes after the last change"),
                kind: ClaimKind::Passes {
                    command: cmd.clone(),
                },
            }
        });
    }
    if checks.is_empty() {
        claims.push(Claim {
            id: "checked".into(),
            text: "Checked after the last change".into(),
            kind: ClaimKind::Checked,
        });
    } else {
        claims.push(Claim {
            id: "tests-intact".into(),
            text: "No test was weakened".into(),
            kind: ClaimKind::TestsIntact,
        });
    }
    let reply_from = last_seq
        .or_else(|| {
            t.logged
                .iter()
                .filter(|l| l.at <= last_at)
                .map(|l| l.id)
                .max()
        })
        .unwrap_or(0);
    for (need, quote) in said_claims(&reply_after(t, reply_from)) {
        claims.push(Claim {
            id: format!("said:{}", need.word()),
            text: format!("The agent said: \u{201c}{quote}\u{201d}"),
            kind: ClaimKind::Said { need, quote },
        });
    }
    let facts = Facts {
        runs,
        changes,
        written,
    };
    let judged = judge_all(&claims, &facts);
    let roll = roll_up(&judged);
    let first_write = writes.first().map(|w| w.seq);
    let agent = first_write
        .and_then(|s| t.proofs.get(&s))
        .map(|p| p.agent.clone())
        .filter(|a| !a.is_empty())
        .or_else(|| writes.first().map(|w| w.agent.clone()))
        .unwrap_or_else(|| t.agent.clone());
    let model = writes
        .iter()
        .rev()
        .find_map(|w| {
            t.proofs
                .get(&w.seq)
                .map(|p| p.model.clone())
                .filter(|m| !m.is_empty())
        })
        .unwrap_or_default();
    // A write still running counts (its lines are the agent's own input); a failed one changed nothing.
    let lines = |f: fn(&Step) -> Option<u32>| -> u32 {
        writes
            .iter()
            .filter(|w| w.status != StepStatus::Failed)
            .filter_map(|w| f(w))
            .sum()
    };
    let (added, removed) = (lines(|w| w.added), lines(|w| w.removed));
    let (risk, risk_why) = risk_of(&judged, added, removed);
    DocProof {
        doc: d.doc.clone(),
        thread_id: t.thread_id,
        thread_title: t.title.clone(),
        parent_id: t.parent_id,
        name: d.name.clone(),
        path: d.path.clone(),
        kind: d.kind,
        language: d.language.clone(),
        agent,
        model,
        first_at,
        last_at,
        added,
        removed,
        writes: writes.len().max(versions.len()),
        running: writes.iter().any(|w| w.status == StepStatus::Running),
        bytes: versions.last().map(|v| v.bytes),
        versions: (!versions.is_empty() && d.kind == "artifact").then_some(versions.len()),
        roll,
        risk,
        risk_why,
        steps: trace,
        evidence,
        claims: judged,
    }
}

/// The project's own test or build runner (`cargo test`, `npm test`, `pnpm build`, `pytest`, `python -m unittest`,
/// `node --test`, `go vet`): the index of its first argument that must stay in the run's folder. The completion gate
/// counts it as a check ([`is_project_check`]).
fn test_or_build(name: &str, a: &[&str]) -> Option<usize> {
    match (name, a.first().copied(), a.get(1).copied()) {
        ("cargo", Some("test" | "check" | "build" | "clippy"), _) => Some(1),
        ("cargo", Some("nextest"), Some("run")) => Some(2),
        ("go", Some("test" | "build" | "vet"), _) => Some(1),
        ("dotnet", Some("test" | "build"), _) => Some(1),
        ("invoke-pester", ..) => Some(0),
        ("npm" | "pnpm" | "yarn", Some("test"), _) => Some(1),
        ("pnpm" | "yarn", Some("build"), _) => Some(1),
        ("npm" | "pnpm" | "yarn", Some("run"), Some("test" | "build")) => Some(2),
        ("pytest", ..) => Some(0),
        ("python" | "python3" | "py", Some("-m"), Some("pytest" | "unittest")) => Some(2),
        ("node", Some("--test"), _) => Some(1),
        _ => None,
    }
}

/// Whether a command the agent ran is a check of its change: every part of it is the project's own test or build
/// runner ([`test_or_build`]) or a no-op ([`harmless_part`]), read as a POSIX shell or PowerShell reads it, with every
/// argument known, none naming a program for it to run ([`runner_runs_a_program`]) and every argument from the
/// runner's on a relative path that never climbs, and no part writes a file. `cd app && npm test | tail -5` is one;
/// `echo npm test`, `npm test --prefix ../other`, `cargo test --config x`, `npm test; rm -rf x` and
/// `dotnet test > out` are not.
/// `pwsh -Command` counts by the script it runs; `-EncodedCommand` and `-File` never do (the script is not read here).
pub fn is_project_check(command: &str) -> bool {
    use crate::lex::{shell_parts, Shell};
    let command = call_inner(command);
    [Shell::Posix, Shell::PowerShell].into_iter().any(|shell| {
        shell_parts(command, shell).is_some_and(|parts| project_check_script(&parts, shell))
    })
}

/// The commands a check's script may hold: at least one part a [`project_check_part`] runner, every other part a
/// [`harmless_part`], and no part writing a file or running input it was not given.
fn project_check_script(parts: &[crate::lex::Part], shell: crate::lex::Shell) -> bool {
    let mut runner = false;
    for p in parts {
        if !p.writes.is_empty() || p.here_string || p.input_unknown || p.background {
            return false;
        }
        if project_check_part(p, shell) {
            runner = true;
        } else if !harmless_part(p, shell) {
            return false;
        }
    }
    runner
}

/// What a check's script may run that changes nothing it proves: a folder move or a print (`cd`, `Set-Location`,
/// `echo`, `Write-Output`), and — only as a pipe's far side, where it sees the check's output and nothing else — a
/// read-only filter (`tail`, `Out-String`). Anything else, a shell or `Out-File` included, is not harmless.
fn harmless_part(p: &crate::lex::Part, shell: crate::lex::Shell) -> bool {
    const NO_OPS: &[&str] = &[
        ":",
        "cd",
        "pwd",
        "set-location",
        "push-location",
        "pop-location",
        "get-location",
        "echo",
        "write-output",
        "write-host",
    ];
    const FILTERS: &[&str] = &[
        "tail",
        "head",
        "cat",
        "grep",
        "egrep",
        "fgrep",
        "rg",
        "ag",
        "ack",
        "wc",
        "sort",
        "uniq",
        "cut",
        "tr",
        "less",
        "more",
        "jq",
        "yq",
        "column",
        "out-string",
        "out-host",
        "out-null",
        "out-default",
        "select-string",
        "select-object",
        "format-table",
        "format-list",
        "format-wide",
        "format-custom",
        "get-member",
    ];
    let Some((name, _)) = p.words.split_first() else {
        return true;
    };
    if name.dynamic {
        return false;
    }
    let n = crate::lex::command_name(name, shell);
    let prog = runner_prog(&n);
    NO_OPS.contains(&prog) || (p.piped && FILTERS.contains(&prog))
}

/// The program a runner name spells once its launcher suffix is off (`npm.cmd` is `npm`).
fn runner_prog(name: &str) -> &str {
    let mut n = name;
    while let Some(e) = [".cmd", ".bat", ".ps1", ".exe"]
        .iter()
        .copied()
        .find(|e| n.ends_with(e))
    {
        n = &n[..n.len() - e.len()];
    }
    n
}

/// One parsed command is a check: its program is a [`test_or_build`] runner (or `pwsh`/`powershell` running one),
/// nothing in it is unknown, and its arguments stay in the run's folder.
fn project_check_part(p: &crate::lex::Part, shell: crate::lex::Shell) -> bool {
    let Some((name, args)) = p.words.split_first() else {
        return false;
    };
    if name.dynamic || args.iter().any(|w| w.dynamic) {
        return false;
    }
    let a: Vec<&str> = args.iter().map(|w| w.text.as_str()).collect();
    let name_text = runner_prog(&crate::lex::command_name(name, shell)).to_string();
    if runner_runs_a_program(&name_text, &a) {
        return false;
    }
    if matches!(name_text.as_str(), "pwsh" | "powershell") {
        return pwsh_project_check(&a);
    }
    test_or_build(&name_text, &a).is_some_and(|from| {
        a.get(from..)
            .unwrap_or_default()
            .iter()
            .all(|x| stays_here(option_value(x)))
    })
}

/// Whether `pwsh`/`powershell`'s arguments run a check: `-Command`/`-c`'s script read again as a command
/// (`pwsh -Command "npm test --prefix ../other"` is judged by what it runs), `-EncodedCommand` and `-File`
/// never (the script is not read here), and every other argument a path that stays in the folder.
fn pwsh_project_check(a: &[&str]) -> bool {
    for (i, x) in a.iter().enumerate() {
        if !stays_here(option_value(x)) {
            return false;
        }
        let n = x.trim_start_matches('-').to_ascii_lowercase();
        if n.is_empty() {
            continue;
        }
        if "encodedcommand".starts_with(n.as_str()) || "file".starts_with(n.as_str()) {
            return false;
        }
        if "command".starts_with(n.as_str()) {
            return is_project_check(&a[i + 1..].join(" "));
        }
    }
    false
}

/// The value of `--option=value`, or the word itself.
fn option_value(x: &str) -> &str {
    match x.split_once('=') {
        Some((k, v)) if k.starts_with('-') => v,
        _ => x,
    }
}

/// Whether a path a check names stays where the check runs: a relative path that never climbs (`..`). A home path (`~`),
/// a drive (`C:x`, `C:\x`) and a rooted path never do.
fn stays_here(p: &str) -> bool {
    let b = p.as_bytes();
    let drive = b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic();
    !p.starts_with('~')
        && !drive
        && !p.starts_with(['/', '\\'])
        && !p.split(['/', '\\']).any(|part| part == "..")
}

/// Whether a project runner ([`test_or_build`]) is given an option that names a program for it to
/// run, with no file of the agent's needed (ticket 39, N3). Documented options only:
/// * cargo: `--config`, whether inline (`build.rustc-wrapper`, `build.rustc`, `target.<triple>.linker` or `.runner`,
///   `host.linker`) or a file, which can set any of those; so every `--config` asks.
/// * go: `-exec` (`go test`, `go run`), `-toolexec` (every build command), `-vettool` (`go vet`), and the linker's
///   `-extld` and `-extar` passed through `-ldflags`.
/// * npm, pnpm, yarn: `--script-shell` (the program a script runs in) and `--node-options` (Node's options for the
///   script, so `--require` or `--import` of a `data:` URL), with `_` for `-` and npm's abbreviations (`--script-sh`).
///
/// An environment variable before the runner (`RUSTC_WRAPPER=curl cargo build`, `GOFLAGS=-toolexec=..`,
/// `npm_config_script_shell=..`) asks already: the command's name is then the assignment.
fn runner_runs_a_program(name: &str, a: &[&str]) -> bool {
    // An option's name without its dashes or value: cargo's `--config=x` is `config`, go's `-exec` and `--exec` `exec`.
    let opts = || {
        a.iter().filter_map(|x| {
            let x = x.strip_prefix('-')?;
            let x = x.strip_prefix('-').unwrap_or(x);
            Some(x.split('=').next().unwrap_or_default().to_ascii_lowercase())
        })
    };
    match name {
        "cargo" => opts().any(|o| o == "config"),
        "go" => {
            opts().any(|o| matches!(o.as_str(), "exec" | "toolexec" | "vettool"))
                || a.iter()
                    .any(|x| x.contains("-extld") || x.contains("-extar"))
        }
        "npm" | "pnpm" | "yarn" => opts().any(|o| {
            let o = o.replace('_', "-");
            ["script-shell", "node-options"]
                .iter()
                .any(|n| o.contains(n) || (o.len() >= 3 && n.starts_with(&o)))
        }),
        _ => false,
    }
}

#[cfg(test)]
mod tests;
