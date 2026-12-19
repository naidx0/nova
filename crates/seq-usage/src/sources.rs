//! Line parsers for Claude Code project JSONL and Codex rollout JSONL.
use crate::{
    CostSource, Freshness, LimitNote, LimitSnapshot, LimitVia, Source, UsageEvent, WindowKind,
};
use serde_json::Value;

fn ts_ms(v: &Value) -> Option<i64> {
    let s = v.get("timestamp")?.as_str()?;
    s.parse::<jiff::Timestamp>()
        .ok()
        .map(|t| t.as_millisecond())
}
fn u(v: &Value, p: &str) -> u64 {
    v.pointer(p).and_then(Value::as_u64).unwrap_or(0)
}

/// Claude: assistant lines with `message.usage`. Dedupe key `message.id:requestId`.
pub fn claude_line(line: &str, account_id: &str, project: &str) -> Option<UsageEvent> {
    // Most lines of a log are not usage; skip the parse of those (a line can be megabytes).
    if !line.contains("\"usage\"") {
        return None;
    }
    let v: Value = crate::json_from_str(line).ok()?;
    let usage = v.pointer("/message/usage")?;
    let _ = usage;
    let mid = v.pointer("/message/id")?.as_str()?;
    let rid = v.get("requestId").and_then(Value::as_str).unwrap_or("");
    let model = claude_model(&v).unwrap_or("unknown").to_string();
    let (input, output) = (
        u(&v, "/message/usage/input_tokens"),
        u(&v, "/message/usage/output_tokens"),
    );
    let (cw, cr) = (
        u(&v, "/message/usage/cache_creation_input_tokens"),
        u(&v, "/message/usage/cache_read_input_tokens"),
    );
    let (cost_usd, cost_source) = match v.get("costUSD").and_then(Value::as_f64) {
        Some(c) => (Some(c), CostSource::Log),
        None => match crate::pricing::cost(&model, input, output, cw, cr) {
            Some(c) => (Some(c), CostSource::Estimate),
            None => (None, CostSource::Unpriced),
        },
    };
    Some(UsageEvent {
        provider: "claude".into(),
        account_id: account_id.into(),
        session_id: claude_session(&v).into(),
        project: project.into(),
        model,
        ts: ts_ms(&v)?,
        input,
        output,
        cache_write: cw,
        cache_read: cr,
        reasoning: 0,
        cost_usd,
        cost_source,
        dedupe_key: format!("claude:{mid}:{rid}"),
        source: crate::Source::Log,
        request_id: mid.into(),
        task_class: crate::RunClass::Unknown,
        sidechain: v
            .get("isSidechain")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        agent_id: v
            .get("agentId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .into(),
    })
}

/// Per-file Codex parser state (the model comes from an earlier `turn_context` line).
#[derive(Debug, Default, Clone)]
pub struct SessionMeta {
    pub session: String,
    pub model: String,
    /// `session_meta.cwd`, used as the project.
    pub cwd: String,
}

pub type CodexState = SessionMeta;

impl SessionMeta {
    /// Share vendor metadata with readers that already decoded the JSON for conversation text.
    pub fn observe(&mut self, provider: &str, v: &Value) {
        if provider == "claude" {
            if self.session.is_empty() {
                self.session = claude_session(v).into();
            }
            if self.cwd.is_empty() {
                self.cwd = v["cwd"].as_str().unwrap_or_default().into();
            }
            if let Some(model) = claude_model(v).filter(|m| !m.is_empty() && !m.starts_with('<')) {
                self.model = model.into();
            }
            return;
        }
        let p = &v["payload"];
        match v["type"].as_str() {
            Some("session_meta") if self.session.is_empty() && self.cwd.is_empty() => {
                self.session = p["id"].as_str().unwrap_or("").into();
                self.cwd = p["cwd"].as_str().unwrap_or("").into();
                // Codex Desktop 0.167+ rollouts carry the model on session_meta with no turn_context line.
                if let Some(m) = p
                    .pointer("/base_instructions/provenance/model")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    self.model = m.into();
                }
            }
            Some("turn_context") => {
                self.model = p["model"].as_str().unwrap_or("").into();
            }
            _ => {}
        }
    }
}

fn claude_model(v: &Value) -> Option<&str> {
    v.pointer("/message/model").and_then(Value::as_str)
}

fn claude_session(v: &Value) -> &str {
    v.get("sessionId")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

pub enum CodexOut {
    Usage(UsageEvent),
    Limit(LimitSnapshot),
}

pub(super) fn codex_delta_prefix(account_id: &str) -> String {
    format!("codex-delta:{}:{account_id}:", account_id.len())
}

/// Codex rollout: `token_count` events carry `last_token_usage` (the delta to count; the total is
/// cumulative) and `rate_limits` (server-side 5 h and weekly percentages).
pub fn codex_line(line: &str, st: &mut CodexState, account_id: &str) -> Vec<CodexOut> {
    if !(line.contains("session_meta")
        || line.contains("turn_context")
        || line.contains("token_count"))
    {
        return vec![];
    }
    let Ok(v) = crate::json_from_str::<Value>(line) else {
        return vec![];
    };
    let p = &v["payload"];
    match v.get("type").and_then(Value::as_str) {
        Some("session_meta" | "turn_context") => {
            st.observe("codex", &v);
            vec![]
        }
        Some("event_msg") if p["type"] == "token_count" => {
            let Some(ts) = ts_ms(&v) else { return vec![] };
            let mut out = vec![];
            if let Some(last) = p.pointer("/info/last_token_usage") {
                let input_all = u(last, "/input_tokens");
                let cached = u(last, "/cached_input_tokens");
                let (input, output) = (input_all.saturating_sub(cached), u(last, "/output_tokens"));
                let model = if st.model.is_empty() {
                    "unknown".into()
                } else {
                    st.model.clone()
                };
                let total = u(p, "/info/total_token_usage/total_tokens");
                let reasoning = u(last, "/reasoning_output_tokens");
                // Without a cumulative count we can recognize a replay, but have no call id.
                let dedupe_key = if total == 0 {
                    format!(
                        "{}{}:{}:{model}:{ts}:{input}:{output}:{cached}:{reasoning}",
                        codex_delta_prefix(account_id),
                        st.session.len(),
                        st.session
                    )
                } else {
                    format!("codex:{}:{total}", st.session)
                };
                let cost_usd = crate::pricing::cost(&model, input, output, 0, cached);
                out.push(CodexOut::Usage(UsageEvent {
                    provider: "codex".into(),
                    account_id: account_id.into(),
                    session_id: st.session.clone(),
                    project: st.cwd.clone(),
                    model,
                    ts,
                    input,
                    output,
                    cache_write: 0,
                    cache_read: cached,
                    reasoning,
                    cost_source: if cost_usd.is_some() {
                        CostSource::Estimate
                    } else {
                        CostSource::Unpriced
                    },
                    cost_usd,
                    dedupe_key,
                    sidechain: false,
                    agent_id: String::new(),
                    source: Source::Log,
                    request_id: if total > 0 && !st.session.is_empty() {
                        format!("codex:{}:{total}", st.session)
                    } else {
                        String::new()
                    },
                    task_class: crate::RunClass::Unknown,
                }));
            }
            for (key, kind) in [
                ("primary", WindowKind::FiveHour),
                ("secondary", WindowKind::Weekly),
            ] {
                let Some(w) = p.pointer(&format!("/rate_limits/{key}")) else {
                    continue;
                };
                let Some(pct) = w.get("used_percent").and_then(Value::as_f64) else {
                    continue;
                };
                let kind =
                    WindowKind::from_minutes(w.get("window_minutes").and_then(Value::as_u64), kind);
                let resets_at = w
                    .get("resets_at")
                    .and_then(Value::as_i64)
                    .map(|s| s * 1000)
                    .or_else(|| {
                        w.get("resets_in_seconds")
                            .and_then(Value::as_i64)
                            .map(|s| ts + s * 1000)
                    });
                out.push(CodexOut::Limit(LimitSnapshot {
                    provider: "codex".into(),
                    account_id: account_id.into(),
                    window: kind,
                    used_pct: pct,
                    resets_at,
                    source: Source::Server,
                    observed_at: ts,
                    freshness: crate::Freshness::Unknown,
                    via: Some(LimitVia::Rollout),
                    note: None,
                    scope: None,
                }));
            }
            out
        }
        _ => vec![],
    }
}

/// Codex app-server `RateLimitSnapshot` as `{"rateLimits": {"primary": {"usedPercent", "windowDurationMins",
/// "resetsAt"}, "secondary": {...}, "individualLimit": {"remainingPercent", "resetsAt"}}}` (`resetsAt` in epoch
/// seconds), or the account's own entry of `rateLimitsByLimitId` (`codex`) when the answer has one. The window kind
/// comes from `windowDurationMins` (300 = 5 h, 10080 = weekly, 43200 = monthly), else primary = 5 h and secondary =
/// weekly; `individualLimit` is the monthly credit cap. A model's own limit (`limitId` other than `codex`) is not the
/// account's allowance and is left out. Ported from T3 Code's `codexRateLimitsToWindows`
/// (`apps/server/src/provider/codexUsageLimits.ts`, MIT, T3 Tools Inc.).
pub fn codex_rate_limits(v: &Value, account_id: &str, now: i64) -> Vec<LimitSnapshot> {
    let Some(rl) = v
        .pointer("/rateLimitsByLimitId/codex")
        .filter(|r| r.is_object())
        .or_else(|| v.get("rateLimits").filter(|r| r.is_object()))
        .filter(|r| r["limitId"].as_str().is_none_or(|id| id == "codex"))
    else {
        return vec![];
    };
    let mut out = vec![];
    for (key, kind) in [
        ("primary", WindowKind::FiveHour),
        ("secondary", WindowKind::Weekly),
    ] {
        let Some(w) = rl.get(key).filter(|w| w.is_object()) else {
            continue;
        };
        let Some(pct) = w.get("usedPercent").and_then(Value::as_f64) else {
            continue;
        };
        let kind =
            WindowKind::from_minutes(w.get("windowDurationMins").and_then(Value::as_u64), kind);
        out.push(LimitSnapshot {
            provider: "codex".into(),
            account_id: account_id.into(),
            window: kind,
            used_pct: pct,
            resets_at: w.get("resetsAt").and_then(reset_ms),
            source: Source::Server,
            observed_at: now,
            freshness: crate::Freshness::Unknown,
            via: Some(LimitVia::AppServer),
            note: None,
            scope: None,
        });
    }
    let credit = &rl["individualLimit"];
    if let Some(left) = credit["remainingPercent"]
        .as_f64()
        .filter(|f| f.is_finite())
    {
        out.push(LimitSnapshot {
            provider: "codex".into(),
            account_id: account_id.into(),
            window: WindowKind::Monthly,
            used_pct: (100.0 - left).clamp(0.0, 100.0),
            resets_at: credit.get("resetsAt").and_then(reset_ms),
            source: Source::Server,
            observed_at: now,
            freshness: crate::Freshness::Unknown,
            via: Some(LimitVia::AppServer),
            note: None,
            scope: Some(crate::CREDIT_SCOPE.into()),
        });
    }
    out
}

fn snap(
    account_id: &str,
    window: WindowKind,
    pct: f64,
    resets_at: Option<i64>,
    source: Source,
    via: LimitVia,
    observed_at: i64,
) -> LimitSnapshot {
    LimitSnapshot {
        provider: "claude".into(),
        account_id: account_id.into(),
        window,
        used_pct: pct,
        resets_at,
        source,
        observed_at,
        freshness: Freshness::Unknown,
        via: Some(via),
        note: None,
        scope: None,
    }
}

/// Window and model scope for a claude 2.1.296 window key (statusline `rate_limits` keys,
/// `unifiedWindows` keys and `rateLimitType` values share these names).
pub fn claude_window(key: &str) -> Option<(WindowKind, Option<LimitNote>)> {
    match key {
        "five_hour" => Some((WindowKind::FiveHour, None)),
        "seven_day" => Some((WindowKind::Weekly, Some(LimitNote::AllModels))),
        "seven_day_opus" => Some((WindowKind::Weekly, Some(LimitNote::OpusOnly))),
        "seven_day_sonnet" => Some((WindowKind::Weekly, Some(LimitNote::SonnetOnly))),
        _ => None,
    }
}

const CLAUDE_KEYS: [&str; 4] = [
    "five_hour",
    "seven_day",
    "seven_day_opus",
    "seven_day_sonnet",
];

/// Epoch seconds (number) or RFC 3339 string to ms.
fn reset_ms(v: &Value) -> Option<i64> {
    v.as_i64()
        .or_else(|| v.as_f64().map(|f| f as i64))
        .map(|s| s * 1000)
        .or_else(|| {
            v.as_str()
                .and_then(|t| t.parse::<jiff::Timestamp>().ok())
                .map(|t| t.as_millisecond())
        })
}

/// The model scope of one of Claude's `model_scoped` weekly windows, by its display name ("Opus", "Sonnet 4.6").
fn scoped_note(display_name: &str) -> Option<LimitNote> {
    let n = display_name.to_lowercase();
    if n.contains("opus") {
        Some(LimitNote::OpusOnly)
    } else if n.contains("sonnet") {
        Some(LimitNote::SonnetOnly)
    } else {
        None
    }
}

/// Claude's `get_usage` control response, the one a limits probe asks for: `rate_limits.{five_hour,seven_day,
/// seven_day_opus,seven_day_sonnet}.{utilization 0-100, resets_at RFC 3339}` and `rate_limits.model_scoped[]`
/// (`display_name`, `utilization`, `resets_at`). Ported from T3 Code's `claudeUsageResponseToLimits`
/// (`apps/server/src/provider/claudeUsageLimits.ts`, MIT, T3 Tools Inc.). Nothing when `rate_limits_available` is
/// false (an API key, Bedrock or Vertex: no plan limits).
pub fn claude_get_usage(v: &Value, account_id: &str, now: i64) -> Vec<LimitSnapshot> {
    if v["rate_limits_available"] != Value::Bool(true) {
        return vec![];
    }
    let Some(rl) = v.get("rate_limits").filter(|r| r.is_object()) else {
        return vec![];
    };
    let one = |w: WindowKind, note: Option<LimitNote>, x: &Value| {
        let pct = x.get("utilization")?.as_f64()?;
        let mut s = snap(
            account_id,
            w,
            pct.clamp(0.0, 100.0),
            x.get("resets_at").and_then(reset_ms),
            Source::Server,
            LimitVia::Probe,
            now,
        );
        s.note = note;
        Some(s)
    };
    let mut out: Vec<LimitSnapshot> = CLAUDE_KEYS
        .iter()
        .filter_map(|k| {
            let (w, note) = claude_window(k)?;
            one(w, note, rl.get(*k)?)
        })
        .collect();
    // Opus and Sonnet keep their notes; any other model ("Fable") is kept under its own name, "Weekly \u{b7} Fable".
    for x in rl["model_scoped"].as_array().into_iter().flatten() {
        let Some(name) = x["display_name"]
            .as_str()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        else {
            continue;
        };
        let note = scoped_note(name);
        let scope = note.is_none().then(|| name.to_string());
        if out
            .iter()
            .any(|s| s.note == note && s.scope == scope && s.window == WindowKind::Weekly)
        {
            continue;
        }
        out.extend(one(WindowKind::Weekly, note, x).map(|mut s| {
            s.scope = scope;
            s
        }));
    }
    out
}

/// One Antigravity quota as a snapshot: `remainingFraction` (0 to 1, left) turned into percent used.
fn antigravity_snap(
    account_id: &str,
    window: WindowKind,
    note: LimitNote,
    q: &Value,
    resets_at: Option<i64>,
    now: i64,
) -> Option<LimitSnapshot> {
    let left = q["remainingFraction"].as_f64().filter(|f| f.is_finite())?;
    let mut s = snap(
        account_id,
        window,
        (1.0 - left.clamp(0.0, 1.0)) * 100.0,
        resets_at,
        Source::Server,
        LimitVia::Probe,
        now,
    );
    s.provider = "antigravity".into();
    s.note = Some(note);
    Some(s)
}

/// Keeps the higher reading of a window seen twice (two endpoints, or two models of one family).
fn keep_worst(out: &mut Vec<LimitSnapshot>, s: LimitSnapshot) {
    match out
        .iter_mut()
        .find(|o| o.window == s.window && o.note == s.note && o.scope == s.scope)
    {
        Some(o) if s.used_pct > o.used_pct => *o = s,
        Some(_) => {}
        None => out.push(s),
    }
}

/// Antigravity's `retrieveUserQuotaSummary` answer, asked at `requested_at`: its 5-hour and weekly buckets, Gemini's
/// and the one Claude and GPT share. Ported from T3 Code's `antigravitySummaryWindows`
/// (`apps/server/src/provider/antigravityUsageLimits.ts`, MIT, T3 Tools Inc.). An untouched bucket reports a rolling
/// full-window reset, which is no reset at all. Argon and Carbon, metered on their own, keep their family's name (the
/// group's, else "Gemini Argon"/"Gemini Carbon"); a bucket with no window length is an `Other` quota.
pub fn antigravity_summary(v: &Value, account_id: &str, requested_at: i64) -> Vec<LimitSnapshot> {
    let groups: Vec<&Value> = match v["groups"].as_array() {
        Some(g)
            if g.iter()
                .any(|g| g["buckets"].as_array().is_some_and(|b| !b.is_empty())) =>
        {
            g.iter().collect()
        }
        _ => vec![v],
    };
    let mut out = vec![];
    for g in &groups {
        let group_name = g["displayName"]
            .as_str()
            .map(str::trim)
            .filter(|n| !n.is_empty());
        for b in g["buckets"].as_array().into_iter().flatten() {
            let id = b["bucketId"].as_str().unwrap_or("");
            if b["disabled"].as_bool() == Some(true) || id.is_empty() {
                continue;
            }
            let (note, scope) = if id.starts_with("gemini-argon-") {
                (
                    LimitNote::Gemini,
                    Some(group_name.unwrap_or("Gemini Argon")),
                )
            } else if id.starts_with("gemini-carbon-") {
                (
                    LimitNote::Gemini,
                    Some(group_name.unwrap_or("Gemini Carbon")),
                )
            } else if id.starts_with("gemini-") {
                (LimitNote::Gemini, None)
            } else if id.starts_with("3p-") {
                (LimitNote::ClaudeGpt, None)
            } else {
                continue;
            };
            let (window, mins) = match b["window"].as_str() {
                Some("5h") => (WindowKind::FiveHour, Some(300)),
                Some("weekly") => (WindowKind::Weekly, Some(7 * 24 * 60)),
                _ => (WindowKind::Other, None),
            };
            let reset = b.get("resetTime").and_then(reset_ms);
            let untouched = b["remainingFraction"].as_f64() == Some(1.0)
                && b.get("description").is_none()
                && reset
                    .zip(mins)
                    .is_some_and(|(r, m)| (r - requested_at - m * 60_000).abs() <= 60_000);
            let reset = if untouched { None } else { reset };
            if let Some(mut s) = antigravity_snap(account_id, window, note, b, reset, requested_at)
            {
                s.scope = scope.map(String::from);
                keep_worst(&mut out, s);
            }
        }
    }
    out
}

/// Gemini CLI's Code Assist `retrieveUserQuota` answer (`{buckets:[{modelId, tokenType, remainingFraction,
/// resetTime}]}`): one quota of kind `other`, the most used bucket of them, since a run stops when any model's runs out.
pub fn gemini_quota(v: &Value, account_id: &str, now: i64) -> Vec<LimitSnapshot> {
    let mut out = vec![];
    for b in v["buckets"].as_array().into_iter().flatten() {
        let Some(left) = b["remainingFraction"].as_f64().filter(|f| f.is_finite()) else {
            continue;
        };
        let mut s = snap(
            account_id,
            WindowKind::Other,
            (1.0 - left.clamp(0.0, 1.0)) * 100.0,
            b.get("resetTime").and_then(reset_ms),
            Source::Server,
            LimitVia::Probe,
            now,
        );
        s.provider = "gemini".into();
        keep_worst(&mut out, s);
    }
    out
}

/// Antigravity's older `fetchAvailableModels` answer: each model's weekly quota, the worst per family. A quota with
/// no window length gets none invented (T3 Code's `modelWindows`).
pub fn antigravity_models(v: &Value, account_id: &str, now: i64) -> Vec<LimitSnapshot> {
    let mut out = vec![];
    for (id, m) in v["models"].as_object().into_iter().flatten() {
        let provider = m["modelProvider"].as_str().unwrap_or("");
        let note = if provider == "MODEL_PROVIDER_GOOGLE" || id.starts_with("gemini-") {
            LimitNote::Gemini
        } else if provider == "MODEL_PROVIDER_ANTHROPIC"
            || provider == "MODEL_PROVIDER_OPENAI"
            || id.starts_with("claude-")
            || id.starts_with("gpt-")
        {
            LimitNote::ClaudeGpt
        } else {
            continue;
        };
        let q = &m["weeklyQuotaInfo"];
        if let Some(s) = antigravity_snap(
            account_id,
            WindowKind::Weekly,
            note,
            q,
            q.get("resetTime").and_then(reset_ms),
            now,
        ) {
            keep_worst(&mut out, s);
        }
    }
    out
}

/// Claude Code statusline input: `rate_limits.{five_hour,seven_day}.{used_percentage,resets_at}`
/// (claude 2.1.296; resets_at in epoch seconds).
pub fn claude_statusline(v: &Value, account_id: &str, now: i64) -> Vec<LimitSnapshot> {
    let Some(rl) = v.get("rate_limits").filter(|r| r.is_object()) else {
        return vec![];
    };
    CLAUDE_KEYS
        .iter()
        .filter_map(|k| {
            let (w, note) = claude_window(k)?;
            let x = rl.get(*k)?;
            let pct = x.get("used_percentage")?.as_f64()?;
            let mut s = snap(
                account_id,
                w,
                pct,
                x.get("resets_at").and_then(reset_ms),
                Source::Server,
                LimitVia::Statusline,
                now,
            );
            s.note = note;
            Some(s)
        })
        .collect()
}

/// A stream-json `rate_limit_event` `utilization` (top level and per `unifiedWindows` entry) as percent used. The stream
/// always sends a 0..1 fraction (captured line in `tests/fixtures/claude-stream-real.jsonl`; T3 Code's
/// `claudeRateLimitEventToUpdate` multiplies by 100 the same way), so the unit is never guessed from the value: 0.008 is
/// 0.8 % and a window over its allowance (1.2) is full. `get_usage` and the statusline send percents and do not come here.
fn stream_pct(fraction: f64) -> f64 {
    (fraction * 100.0).clamp(0.0, 100.0)
}

/// Claude stream-json `{"type":"rate_limit_event","rate_limit_info":{status, resetsAt, rateLimitType,
/// utilization, unifiedWindows}}`.
pub fn claude_rate_limit_event(v: &Value, account_id: &str, now: i64) -> Vec<LimitSnapshot> {
    if v.get("type").and_then(Value::as_str) != Some("rate_limit_event") {
        return vec![];
    }
    let info = &v["rate_limit_info"];
    let mut out: Vec<LimitSnapshot> = CLAUDE_KEYS
        .iter()
        .filter_map(|k| {
            let (w, note) = claude_window(k)?;
            let x = info.pointer(&format!("/unifiedWindows/{k}"))?;
            let pct = stream_pct(x.get("utilization")?.as_f64()?);
            let mut s = snap(
                account_id,
                w,
                pct,
                x.get("resetsAt").and_then(reset_ms),
                Source::Server,
                LimitVia::RateLimitEvent,
                now,
            );
            s.note = note;
            Some(s)
        })
        .collect();
    let window = match info["rateLimitType"].as_str() {
        None => Some((WindowKind::FiveHour, None)),
        Some(k) => claude_window(k),
    };
    let rejected = info["status"] == "rejected";
    // Rejected: the server stopped a call on the window it names, so that window is used up, whatever utilization
    // `unifiedWindows` carries for it (plan 0.6). It keeps its own reset; the other windows keep their readings.
    if let Some((w, note)) = window.filter(|_| rejected && !out.is_empty()) {
        match out.iter_mut().find(|s| s.window == w && s.note == note) {
            Some(s) => s.used_pct = 100.0,
            None => {
                let mut s = snap(
                    account_id,
                    w,
                    100.0,
                    info.get("resetsAt").and_then(reset_ms),
                    Source::Server,
                    LimitVia::RateLimitEvent,
                    now,
                );
                s.note = note;
                out.push(s);
            }
        }
    }
    if out.is_empty() {
        let pct = if rejected {
            Some(100.0)
        } else {
            info["utilization"].as_f64().map(stream_pct)
        };
        if let (Some((w, note)), Some(p)) = (window, pct) {
            let mut s = snap(
                account_id,
                w,
                p,
                info.get("resetsAt").and_then(reset_ms),
                Source::Server,
                LimitVia::RateLimitEvent,
                now,
            );
            s.note = note;
            out.push(s);
        }
    }
    out
}

/// Log-derived Claude limit: an API error line "Claude AI usage limit reached|<epoch s>" means the
/// window is at 100 % until the reset. `rate_limit_event` lines found in a log are read too.
pub fn claude_limit_line(line: &str, account_id: &str) -> Vec<LimitSnapshot> {
    if !line.contains("limit") {
        return vec![];
    }
    let Ok(v) = crate::json_from_str::<Value>(line) else {
        return vec![];
    };
    let Some(ts) = ts_ms(&v) else { return vec![] };
    let ev = claude_rate_limit_event(&v, account_id, ts);
    if !ev.is_empty() {
        return ev;
    }
    // Only the CLI's own error line counts. User messages, assistant prose and sub-agent hand-back
    // reports that merely mention "limit reached" are conversation, not a limit.
    if v.get("type").and_then(Value::as_str) != Some("assistant")
        || v.get("isApiErrorMessage").and_then(Value::as_bool) != Some(true)
    {
        return vec![];
    }
    let text: String = v
        .pointer("/message/content")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|c| c["text"].as_str()).collect())
        .or_else(|| {
            v.pointer("/message/content")
                .and_then(Value::as_str)
                .map(String::from)
        })
        .unwrap_or_default();
    let lower = text.to_lowercase();
    if !lower.contains("limit reached") {
        return vec![];
    }
    let resets = text
        .rsplit_once('|')
        .and_then(|(_, r)| r.trim().parse::<i64>().ok())
        .map(|s| s * 1000);
    // A limit with no reset time is not a reading: nothing says when it ends, so it is never shown (fail closed).
    let Some(resets) = resets else {
        return vec![];
    };
    let resets = Some(resets);
    // claude 2.1.296 limit labels: "session limit", "weekly limit", "Opus limit", "Sonnet limit".
    let key = if lower.contains("opus limit") {
        "seven_day_opus"
    } else if lower.contains("sonnet limit") {
        "seven_day_sonnet"
    } else if lower.contains("weekly") {
        "seven_day"
    } else {
        "five_hour"
    };
    let (window, note) = claude_window(key).unwrap_or((WindowKind::FiveHour, None));
    let mut s = snap(
        account_id,
        window,
        100.0,
        resets,
        Source::Log,
        LimitVia::Log,
        ts,
    );
    s.note = note;
    vec![s]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Antigravity's quota summary: Gemini's and the shared Claude and GPT buckets, percent used from the fraction left,
    /// an untouched bucket's rolling reset dropped, Argon under its group's name and a bucket with no known window as an
    /// `Other` quota; only a disabled one is left out. The older models answer, the worst per family.
    #[test]
    fn antigravity_reads_every_bucket_but_a_disabled_one() {
        let at = 1_795_000_000_000_i64;
        let iso = |ms: i64| jiff::Timestamp::from_millisecond(ms).unwrap().to_string();
        let v = serde_json::json!({
            "groups": [
                { "displayName": "Gemini", "buckets": [
                    { "bucketId": "gemini-5h", "window": "5h", "remainingFraction": 0.25, "resetTime": iso(at + 3_600_000), "description": "used" },
                    { "bucketId": "gemini-weekly", "window": "weekly", "remainingFraction": 1.0, "resetTime": iso(at + 7 * 86_400_000) },
                    { "bucketId": "gemini-argon-5h", "window": "5h", "remainingFraction": 0.0 },
                    { "bucketId": "gemini-daily", "window": "daily", "remainingFraction": 0.5 }
                ]},
                { "displayName": "Claude & GPT", "buckets": [
                    { "bucketId": "3p-weekly", "window": "weekly", "remainingFraction": 1.4 },
                    { "bucketId": "3p-5h", "window": "5h", "remainingFraction": 0.9, "disabled": true }
                ]}
            ]
        });
        let got = antigravity_summary(&v, "agy", at);
        let find = |w: WindowKind, n: LimitNote| {
            got.iter()
                .find(|s| s.window == w && s.note == Some(n))
                .map(|s| (s.used_pct, s.resets_at))
        };
        assert_eq!(
            find(WindowKind::FiveHour, LimitNote::Gemini),
            Some((75.0, Some(at + 3_600_000)))
        );
        assert_eq!(
            find(WindowKind::Weekly, LimitNote::Gemini),
            Some((0.0, None)),
            "untouched: no reset"
        );
        assert_eq!(
            find(WindowKind::Weekly, LimitNote::ClaudeGpt),
            Some((0.0, None)),
            "clamped"
        );
        let argon = got
            .iter()
            .find(|s| s.scope.is_some())
            .map(|s| (s.window, s.used_pct, s.label()));
        assert_eq!(
            argon,
            Some((WindowKind::FiveHour, 100.0, "Gemini \u{b7} 5-hour".into())),
            "argon keeps its group's name"
        );
        assert_eq!(
            find(WindowKind::Other, LimitNote::Gemini),
            Some((50.0, None)),
            "daily: a quota with no length"
        );
        assert_eq!(
            got.len(),
            5,
            "only the disabled bucket is left out: {got:?}"
        );
        assert!(got
            .iter()
            .all(|s| s.provider == "antigravity" && s.via == Some(LimitVia::Probe)));
        let models = serde_json::json!({ "models": {
            "gemini-3-pro": { "modelProvider": "MODEL_PROVIDER_GOOGLE", "weeklyQuotaInfo": { "remainingFraction": 0.6 } },
            "claude-sonnet": { "weeklyQuotaInfo": { "remainingFraction": 0.9 } },
            "gpt-5": { "modelProvider": "MODEL_PROVIDER_OPENAI", "weeklyQuotaInfo": { "remainingFraction": 0.5 }, "quotaInfo": { "remainingFraction": 0.1 } },
            "other": { "weeklyQuotaInfo": { "remainingFraction": 0.0 } }
        }});
        let got = antigravity_models(&models, "agy", at);
        assert_eq!(got.len(), 2);
        assert!(
            got.iter()
                .any(|s| s.note == Some(LimitNote::ClaudeGpt) && (s.used_pct - 50.0).abs() < 1e-9),
            "the worst of a family"
        );
    }

    /// Claude's `get_usage` answer, as the CLI's control protocol words it (claude 2.1.x): the session and weekly windows,
    /// a model-scoped weekly one, in percent with RFC 3339 resets. An API key answers `rate_limits_available: false`.
    #[test]
    fn claude_get_usage_reads_its_windows_and_an_api_key_has_none() {
        let v: Value = serde_json::json!({
            "rate_limits_available": true,
            "rate_limits": {
                "five_hour": { "utilization": 37.0, "resets_at": "2026-11-22T22:00:00Z" },
                "seven_day": { "utilization": 112.0, "resets_at": "2026-11-27T09:00:00Z" },
                "model_scoped": [{ "display_name": "Opus", "utilization": 64.5, "resets_at": "2026-11-27T09:00:00Z" }],
                "extra_usage": { "is_enabled": false }
            }
        });
        let got = claude_get_usage(&v, "acc", 5);
        let find = |w: WindowKind, n: Option<LimitNote>| {
            got.iter()
                .find(|s| s.window == w && s.note == n)
                .map(|s| (s.used_pct, s.resets_at))
        };
        assert_eq!(
            find(WindowKind::FiveHour, None),
            Some((37.0, Some(1_795_384_800_000)))
        );
        assert_eq!(
            find(WindowKind::Weekly, Some(LimitNote::AllModels)).map(|x| x.0),
            Some(100.0),
            "clamped as T3 does"
        );
        assert_eq!(
            find(WindowKind::Weekly, Some(LimitNote::OpusOnly)).map(|x| x.0),
            Some(64.5)
        );
        assert!(got.iter().all(|s| s.via == Some(LimitVia::Probe)
            && s.source == Source::Server
            && s.observed_at == 5));
        let key = serde_json::json!({ "rate_limits_available": false, "rate_limits": null });
        assert!(claude_get_usage(&key, "acc", 5).is_empty());
    }

    /// Plan 0.6: a `rejected` event is the server saying the window is used up. With `unifiedWindows` present, the window
    /// it names (`rateLimitType`) reads 100 %, whatever utilization the event carries for it; the other windows keep theirs.
    #[test]
    fn a_rejected_event_is_100_percent_of_its_window_even_with_unified_windows() {
        let ev = |status: &str, kind: &str| -> Value {
            crate::json_from_str(&format!(
                r#"{{"type":"rate_limit_event","rate_limit_info":{{"status":"{status}","resetsAt":1893456000,"rateLimitType":"{kind}","overageStatus":"rejected","unifiedWindows":{{"five_hour":{{"utilization":0.97,"resetsAt":1893456000}},"seven_day":{{"utilization":0.4,"resetsAt":1894060800}}}}}}}}"#
            ))
            .unwrap()
        };
        let pct = |v: &Value, w: WindowKind| {
            claude_rate_limit_event(v, "acc", 1)
                .iter()
                .find(|s| s.window == w)
                .map(|s| (s.used_pct.round(), s.resets_at))
        };
        let five = Some((100.0, Some(1_893_456_000_000)));
        assert_eq!(
            pct(&ev("rejected", "five_hour"), WindowKind::FiveHour),
            five
        );
        assert_eq!(
            pct(&ev("rejected", "five_hour"), WindowKind::Weekly),
            Some((40.0, Some(1_894_060_800_000)))
        );
        // The weekly window rejected: that one is full (until its own reset), the 5-hour one reads as it is.
        assert_eq!(
            pct(&ev("rejected", "seven_day"), WindowKind::Weekly),
            Some((100.0, Some(1_894_060_800_000)))
        );
        assert_eq!(
            pct(&ev("rejected", "seven_day"), WindowKind::FiveHour),
            Some((97.0, Some(1_893_456_000_000)))
        );
        // A rejected window the event gives no utilization for is added, full until the event's reset.
        let opus = claude_rate_limit_event(&ev("rejected", "seven_day_opus"), "acc", 1);
        let o = opus
            .iter()
            .find(|s| s.note == Some(LimitNote::OpusOnly))
            .unwrap();
        assert_eq!(
            (o.window, o.used_pct, o.resets_at),
            (WindowKind::Weekly, 100.0, Some(1_893_456_000_000))
        );
        // Negative controls: an allowed event (its overage rejected) reads its utilization; an unknown window type
        // (overage) marks nothing full.
        assert_eq!(
            pct(&ev("allowed", "five_hour"), WindowKind::FiveHour),
            Some((97.0, Some(1_893_456_000_000)))
        );
        assert!(
            claude_rate_limit_event(&ev("rejected", "overage"), "acc", 1)
                .iter()
                .all(|s| s.used_pct < 100.0)
        );
    }

    /// The stream's `utilization` is always a 0..1 fraction (the real line below is from `tests/fixtures/claude-stream-real.jsonl`;
    /// T3 Code's `claudeRateLimitEventToUpdate` reads it the same way), never guessed from its size: 0.008 is 0.8 %, 1.0
    /// is 100 %, and a window over its allowance (1.2) is full, not 1.2 %. Both the per-window and the top-level reading.
    #[test]
    fn stream_utilization_is_a_fraction_whatever_its_size() {
        let real = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1792695600,"rateLimitType":"five_hour","overageStatus":"rejected","overageDisabledReason":"org_level_disabled_until","isUsingOverage":false,"unifiedWindows":{"five_hour":{"utilization":0.05,"resetsAt":1792695600},"seven_day":{"utilization":0.01,"resetsAt":1793275200}}},"uuid":"0b4b5ba2-cc70-4b36-aa13-81937d2d54ac","session_id":"s"}"#;
        let got = claude_rate_limit_event(&crate::json_from_str(real).unwrap(), "acc", 1);
        let at = |w: WindowKind| got.iter().find(|s| s.window == w).map(|s| s.used_pct);
        assert_eq!(
            at(WindowKind::FiveHour).map(|p| (p * 1e6).round() / 1e6),
            Some(5.0)
        );
        assert_eq!(
            at(WindowKind::Weekly).map(|p| (p * 1e6).round() / 1e6),
            Some(1.0)
        );
        for (u, want) in [(0.008, 0.8), (1.0, 100.0), (1.2, 100.0), (0.0, 0.0)] {
            let unified = format!(
                r#"{{"type":"rate_limit_event","rate_limit_info":{{"status":"allowed","rateLimitType":"five_hour","unifiedWindows":{{"five_hour":{{"utilization":{u},"resetsAt":1792695600}}}}}}}}"#
            );
            let top = format!(
                r#"{{"type":"rate_limit_event","rate_limit_info":{{"status":"allowed_warning","rateLimitType":"five_hour","utilization":{u},"resetsAt":1792695600}}}}"#
            );
            for line in [unified, top] {
                let s = claude_rate_limit_event(&crate::json_from_str(&line).unwrap(), "acc", 1);
                assert_eq!(s.len(), 1, "{line}");
                assert!(
                    (s[0].used_pct - want).abs() < 1e-9,
                    "{u} read as {} %, want {want} %",
                    s[0].used_pct
                );
            }
        }
    }
}
