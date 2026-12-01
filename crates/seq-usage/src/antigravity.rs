//! Antigravity's token usage, read from the CLI's own conversation stores (`~/.gemini/antigravity-cli/conversations/
//! *.db`, SQLite holding protobuf blobs). Ported from T3 Code's reader (`apps/server/src/provider/Drivers/
//! antigravityUsageReader.ts` and `AntigravityUsage.ts`, MIT, T3 Tools Inc.): each generation and step records the
//! tokens of its model call and of every retry; the same call can be written to more than one store, so records that
//! share an id are merged (the larger count wins) before they become usage rows. Nothing here reads a credential or
//! goes on the network.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::{CostSource, RunClass, Source, UsageEvent};

/// One protobuf field's value: a varint, or the bytes of a length-delimited (or fixed) field.
#[derive(Clone, Debug)]
enum Val {
    Int(u64),
    Bytes(Vec<u8>),
}

type Fields = HashMap<u64, Vec<Val>>;

/// A protobuf message's fields, by number. Unknown wire types and truncated fields are an error.
fn fields(bytes: &[u8]) -> Result<Fields, String> {
    let mut at = 0usize;
    let mut out: Fields = HashMap::new();
    let varint = |at: &mut usize| -> Result<u64, String> {
        let mut v: u64 = 0;
        for shift in (0..70).step_by(7) {
            let b = *bytes.get(*at).ok_or("truncated varint")?;
            *at += 1;
            if shift == 63 && b > 1 {
                return Err("varint overflow".into());
            }
            v |= u64::from(b & 127) << shift;
            if b < 128 {
                return Ok(v);
            }
        }
        Err("varint too long".into())
    };
    while at < bytes.len() {
        let tag = varint(&mut at)?;
        let (number, wire) = (tag / 8, tag % 8);
        if number == 0 {
            return Err("field 0".into());
        }
        let val = match wire {
            0 => Val::Int(varint(&mut at)?),
            1 | 2 | 5 => {
                let len = match wire {
                    2 => usize::try_from(varint(&mut at)?).map_err(|_| "length")?,
                    1 => 8,
                    _ => 4,
                };
                if len > bytes.len() - at {
                    return Err("truncated field".into());
                }
                let b = bytes[at..at + len].to_vec();
                at += len;
                if wire != 2 {
                    continue;
                }
                Val::Bytes(b)
            }
            _ => return Err("unsupported wire type".into()),
        };
        out.entry(number).or_default().push(val);
    }
    Ok(out)
}

fn int(f: &Fields, k: u64) -> u64 {
    match f.get(&k).and_then(|v| v.first()) {
        Some(Val::Int(n)) => *n,
        _ => 0,
    }
}

fn bytes(f: &Fields, k: u64) -> Option<&[u8]> {
    match f.get(&k).and_then(|v| v.first()) {
        Some(Val::Bytes(b)) => Some(b),
        _ => None,
    }
}

fn nested(f: &Fields, k: u64) -> Result<Fields, String> {
    bytes(f, k).map_or(Ok(HashMap::new()), fields)
}

fn text(f: &Fields, k: u64) -> String {
    bytes(f, k)
        .and_then(|b| std::str::from_utf8(b).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn timestamp(f: &Fields) -> Option<i64> {
    let s = int(f, 1) as i64;
    (s > 0).then(|| s * 1000 + int(f, 2) as i64 / 1_000_000)
}

/// The model ids older records carry without a name (T3 Code's table, cross-checked by them against ccusage).
fn model_by_id(id: u64) -> Option<&'static str> {
    Some(match id {
        246 => "gemini-2.5-pro",
        312 => "gemini-2.5-flash",
        313 | 329 => "gemini-2.5-flash-thinking",
        330 => "gemini-2.5-flash-lite",
        281 | 282 => "claude-sonnet-4",
        290 | 291 => "claude-opus-4",
        333 | 334 => "claude-sonnet-4-5",
        340 | 341 => "claude-haiku-4-5",
        342 => "gpt-oss-120b-medium",
        1026 => "claude-opus-4-6",
        1035 => "claude-sonnet-4-6",
        1016 | 1036 | 1037 => "gemini-3.1-pro",
        1018 | 1084 | 1047 => "gemini-3-flash-preview",
        1020 => "gemini-3.5-flash-medium",
        1021 => "gemini-3.1-flash-image",
        1050 => "gemini-3.1-flash-lite",
        1071 => "gemini-3.6-flash-high",
        1072 => "gemini-3.6-flash-medium",
        1073 => "gemini-3.6-flash-low",
        1132 | 1133 => "gemini-3.5-flash-high",
        1187 => "gemini-3.5-flash-extra-low",
        1196 | 1266 => "gemini-3.6-flash",
        1298 => "gemini-3.7-flash-high",
        1299 => "gemini-3.7-flash-medium",
        1300 => "gemini-3.7-flash-low",
        1301 => "gemini-3.7-flash-tiered",
        1318 => "gemini-3.8-flash-high",
        1319 => "gemini-3.8-flash-medium",
        1320 => "gemini-3.8-flash-low",
        1322 => "gemini-3.8-flash-tiered",
        1402 => "claude-opus-5-5",
        1417..=1419 => "gemini-4-argon",
        1537 => "gemini-pro-orchestrator-neon",
        _ => return None,
    })
}

/// A display name as a model id: "Claude 4.5 Sonnet (Thinking)" -> "claude-sonnet-4-5-thinking".
fn model_name(name: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    let mut n = name.to_lowercase();
    if let (Some(open), true) = (n.rfind('('), n.trim_end().ends_with(')')) {
        let inner = n[open + 1..].trim_end().trim_end_matches(')').to_string();
        n = format!("{}-{inner}", n[..open].trim_end());
    }
    let n = n.split_whitespace().collect::<Vec<_>>().join("-");
    if let Some(rest) = n.strip_prefix("claude-") {
        // claude-4.5-sonnet -> claude-sonnet-4-5
        let mut parts = rest.splitn(3, '-');
        let (a, b, tail) = (
            parts.next().unwrap_or(""),
            parts.next().unwrap_or(""),
            parts.next(),
        );
        let swapped = if a.chars().next().is_some_and(|c| c.is_ascii_digit())
            && matches!(b, "sonnet" | "opus" | "haiku")
        {
            match tail {
                Some(t) => format!("claude-{b}-{a}-{t}"),
                None => format!("claude-{b}-{a}"),
            }
        } else {
            n.clone()
        };
        return swapped.replace('.', "-");
    }
    n
}

/// A real model id, not a router or agent alias.
fn concrete(model: &str) -> bool {
    let named = (model.starts_with("gemini-")
        && model[7..].starts_with(|c: char| c.is_ascii_digit()))
        || ["claude-sonnet-", "claude-opus-", "claude-haiku-"]
            .iter()
            .any(|p| {
                model
                    .strip_prefix(p)
                    .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
            })
        || model.starts_with("gpt-");
    let alias = matches!(
        model,
        "gemini-3-flash-a"
            | "gemini-3-flash-b"
            | "gemini-3-flash-agent"
            | "gemini-3-flash-agent-a"
            | "gemini-3-flash-agent-b"
    );
    named && !alias
}

/// The model whose price a usage row takes: effort and routing variants share their base's
/// (T3 Code's `antigravityRateModel`).
pub fn rate_model(model: &str) -> String {
    const SUFFIXES: [&str; 9] = [
        "-extra-low",
        "-low",
        "-medium",
        "-high",
        "-tiered",
        "-control",
        "-thinking",
        "-agent",
        "-orchestrator",
    ];
    let base = SUFFIXES
        .iter()
        .find_map(|s| model.strip_suffix(s))
        .unwrap_or(model);
    match model {
        "gemini-3-flash-a"
        | "gemini-3-flash-b"
        | "gemini-3-flash-agent"
        | "gemini-3-flash-agent-a"
        | "gemini-3-flash-agent-b" => "gemini-3.5-flash".into(),
        "gemini-3.7-flash-safety-le" => "gemini-3.7-flash".into(),
        "gemini-pro-orchestrator-neon" => "gemini-4-neon".into(),
        "gemini-pro-orchestrator-g1-pro" => "gemini-4-argon".into(),
        _ if base == "gemini-3-flash" => "gemini-3-flash-preview".into(),
        _ => base.into(),
    }
}

struct Meta {
    model: String,
    model_id: u64,
    ts: Option<i64>,
    usages: Vec<Fields>,
}

fn metadata(blob: &[u8], step: bool) -> Result<Meta, String> {
    let root = fields(blob)?;
    if !step && bytes(&root, 1).is_none() {
        return Err("no generation metadata".into());
    }
    let data = if step { root } else { nested(&root, 1)? };
    let model = if step {
        nested(&data, 24)?
    } else {
        data.clone()
    };
    let primary = bytes(&data, if step { 9 } else { 4 })
        .map(fields)
        .transpose()?;
    let mut usages: Vec<Fields> = primary.iter().cloned().collect();
    for r in data
        .get(&(if step { 28 } else { 17 }))
        .into_iter()
        .flatten()
    {
        let Val::Bytes(b) = r else {
            return Err("retry".into());
        };
        if let Some(u) = bytes(&fields(b)?, 2) {
            usages.push(fields(u)?);
        }
    }
    let names = [
        text(&model, if step { 12 } else { 19 }),
        text(&model, if step { 8 } else { 21 }),
    ]
    .map(|n| model_name(&n));
    let name = names
        .iter()
        .find(|n| concrete(n))
        .or_else(|| {
            names
                .iter()
                .find(|n| !n.is_empty() && !n.starts_with("model_") && !n.starts_with("model-"))
        })
        .cloned()
        .unwrap_or_default();
    let model_id = match int(&model, if step { 1 } else { 3 }) {
        0 => primary.as_ref().map_or(0, |p| int(p, 1)),
        n => n,
    };
    let ts = if step {
        timestamp(&nested(&data, 8)?).or(timestamp(&nested(&data, 1)?))
    } else {
        timestamp(&nested(&nested(&data, 9)?, 4)?)
    };
    Ok(Meta {
        model: name,
        model_id,
        ts,
        usages,
    })
}

/// One usage record before the merge, with how sure its model and time are.
#[derive(Clone, Debug)]
struct Candidate {
    session: String,
    ts: i64,
    model: String,
    model_id: u64,
    model_quality: u8,
    ts_quality: u8,
    keys: Vec<String>,
    dedupe: String,
    input: u64,
    cache_read: u64,
    cache_write: u64,
    output: u64,
    reasoning: u64,
}

/// What one store gave: its records and the model names it saw by id.
pub struct Store {
    candidates: Vec<Candidate>,
    models: Vec<(u64, String)>,
}

/// Reads one conversation store, read-only. `None` when it is not one (the CLI's `conversation_summaries.db`).
pub fn read_store(path: &Path) -> Result<Option<Store>, String> {
    let conn = rusqlite::Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| e.to_string())?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(100));
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
        .map_err(|e| e.to_string())?;
    let has = |t: &str| tables.iter().any(|x| x == t);
    if !has("gen_metadata") && !has("steps") {
        return Ok(None);
    }
    let session = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let fallback = std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64);
    // One row at a time: a generation row can hold megabytes of context.
    let read = |sql: &str, step: bool| -> Result<Vec<(i64, Meta)>, String> {
        let mut st = conn.prepare(sql).map_err(|e| e.to_string())?;
        let mut rows = st.query([]).map_err(|e| e.to_string())?;
        let mut out = vec![];
        while let Some(r) = rows.next().map_err(|e| e.to_string())? {
            let idx: i64 = r.get(0).map_err(|e| e.to_string())?;
            let blob: Option<Vec<u8>> = r.get(1).map_err(|e| e.to_string())?;
            let Some(blob) = blob else { continue };
            out.push((idx, metadata(&blob, step)?));
        }
        out.sort_by_key(|(i, _)| *i);
        Ok(out)
    };
    let gens = if has("gen_metadata") {
        read("SELECT idx, data FROM gen_metadata ORDER BY rowid", false)?
    } else {
        vec![]
    };
    let steps = if has("steps") {
        read("SELECT idx, metadata FROM steps ORDER BY rowid", true)?
    } else {
        vec![]
    };
    let mut trajectory: Option<i64> = None;
    if has("trajectory_metadata_blob") {
        let blobs: Vec<Vec<u8>> = conn
            .prepare("SELECT data FROM trajectory_metadata_blob")
            .and_then(|mut s| s.query_map([], |r| r.get(0))?.collect())
            .map_err(|e| e.to_string())?;
        for b in blobs {
            if trajectory.is_none() {
                trajectory = timestamp(&nested(&fields(&b)?, 2)?);
            }
        }
    }
    let mut models = vec![];
    for (_, m) in gens.iter().chain(steps.iter()) {
        if m.model_id > 0 && concrete(&m.model) {
            models.push((m.model_id, m.model.clone()));
        }
    }
    let by_idx: HashMap<i64, &Meta> = gens.iter().map(|(i, m)| (*i, m)).collect();
    let mut candidates = vec![];
    for (source, entries) in [("step", &steps), ("generation", &gens)] {
        for (index, (idx, m)) in entries.iter().enumerate() {
            for (ui, u) in m.usages.iter().enumerate() {
                let model_id = match int(u, 1) {
                    0 => m.model_id,
                    n => n,
                };
                let matches = |x: &Meta| model_id == 0 || x.model_id == model_id;
                let gen = (source == "step")
                    .then(|| by_idx.get(idx).copied())
                    .flatten();
                let model = if matches(m) && !m.model.is_empty() {
                    m.model.clone()
                } else if let Some(g) = gen.filter(|g| matches(g)) {
                    g.model.clone()
                } else {
                    String::new()
                };
                let output = int(u, 3).max(int(u, 9) + int(u, 10));
                let (input, cache_read, cache_write) = (int(u, 2), int(u, 5), int(u, 4));
                if input + cache_read + cache_write + output == 0 {
                    continue;
                }
                let keys: Vec<String> = [11u64, 12, 7]
                    .iter()
                    .filter_map(|k| {
                        Some(text(u, *k))
                            .filter(|t| !t.is_empty())
                            .map(|t| format!("antigravity:{k}:{t}"))
                    })
                    .collect();
                candidates.push(Candidate {
                    dedupe: keys
                        .first()
                        .cloned()
                        .unwrap_or_else(|| format!("antigravity:{session}:{source}:{index}:{ui}")),
                    session: session.clone(),
                    ts: m.ts.or(trajectory).unwrap_or(fallback),
                    model_quality: if concrete(&model) {
                        4
                    } else if model.is_empty() {
                        0
                    } else {
                        1
                    },
                    model,
                    model_id,
                    ts_quality: if m.ts.is_some() {
                        2
                    } else if trajectory.is_some() {
                        1
                    } else {
                        0
                    },
                    keys,
                    input,
                    cache_read,
                    cache_write,
                    output,
                    reasoning: output.min(int(u, 9)),
                });
            }
        }
    }
    Ok(Some(Store { candidates, models }))
}

/// Merges the stores' records into usage rows at or after `since` (ms), for `account_id`: a model named in one store
/// names the same id in the others (unless two names disagree), records that share an id are one call.
pub fn events(stores: Vec<Store>, account_id: &str, since: i64) -> Vec<UsageEvent> {
    // Learned names: an id two stores name differently names nothing.
    let mut learned: HashMap<u64, Option<String>> = HashMap::new();
    for s in &stores {
        for (id, m) in &s.models {
            let e = learned.entry(*id).or_insert_with(|| Some(m.clone()));
            if e.as_deref() != Some(m.as_str()) {
                *e = None;
            }
        }
    }
    let mut groups: Vec<(Candidate, usize)> = vec![]; // (record, parent)
    let mut ids: HashMap<String, usize> = HashMap::new();
    fn find(g: &mut [(Candidate, usize)], mut i: usize) -> usize {
        while g[i].1 != i {
            g[i].1 = g[g[i].1].1;
            i = g[i].1;
        }
        i
    }
    for s in stores {
        for mut c in s.candidates {
            let known = learned.get(&c.model_id).cloned().flatten();
            let fallback = if learned.get(&c.model_id).is_some_and(|l| l.is_none()) {
                None
            } else {
                model_by_id(c.model_id)
            };
            let (model, q) = if c.model_quality == 4 {
                (c.model.clone(), 4)
            } else if let Some(k) = known {
                (k, 3)
            } else if let Some(f) = fallback {
                (f.to_string(), 2)
            } else if !c.model.is_empty() {
                (c.model.clone(), c.model_quality)
            } else if c.model_id > 0 {
                (format!("antigravity-model-{}", c.model_id), 0)
            } else {
                ("antigravity-unknown".to_string(), 0)
            };
            c.model = model;
            c.model_quality = q;
            let i = groups.len();
            let keys = c.keys.clone();
            groups.push((c, i));
            for k in keys {
                if let Some(&j) = ids.get(&k) {
                    let (a, b) = (find(&mut groups, i), find(&mut groups, j));
                    if a != b {
                        // The earlier record keeps its identity; counts take the larger, model and time the surer.
                        let (keep, gone) = if a < b { (a, b) } else { (b, a) };
                        let src = groups[gone].0.clone();
                        let t = &mut groups[keep].0;
                        t.input = t.input.max(src.input);
                        t.cache_read = t.cache_read.max(src.cache_read);
                        t.cache_write = t.cache_write.max(src.cache_write);
                        t.output = t.output.max(src.output);
                        t.reasoning = t.reasoning.max(src.reasoning);
                        if src.model_quality > t.model_quality {
                            t.model = src.model.clone();
                            t.model_quality = src.model_quality;
                        }
                        if src.ts_quality > t.ts_quality
                            || (src.ts_quality == t.ts_quality && src.ts < t.ts)
                        {
                            t.ts = src.ts;
                            t.ts_quality = src.ts_quality;
                        }
                        groups[gone].1 = keep;
                    }
                }
                ids.insert(k, find(&mut groups, i));
            }
        }
    }
    (0..groups.len())
        .filter(|&i| groups[i].1 == i && groups[i].0.ts >= since)
        .map(|i| {
            let c = &groups[i].0;
            // Priced at the base model's rates (an effort or routing variant shares them).
            let cost = crate::pricing::cost(
                &rate_model(&c.model),
                c.input,
                c.output,
                c.cache_write,
                c.cache_read,
            );
            UsageEvent {
                provider: "antigravity".into(),
                account_id: account_id.into(),
                session_id: c.session.clone(),
                project: String::new(),
                model: c.model.clone(),
                ts: c.ts,
                input: c.input,
                output: c.output,
                cache_write: c.cache_write,
                cache_read: c.cache_read,
                reasoning: c.reasoning,
                cost_usd: cost,
                cost_source: if cost.is_some() {
                    CostSource::Estimate
                } else {
                    CostSource::Unpriced
                },
                dedupe_key: c.dedupe.clone(),
                sidechain: false,
                agent_id: String::new(),
                source: Source::Log,
                request_id: String::new(),
                task_class: RunClass::default(),
            }
        })
        .collect()
}

fn conversation_roots(base: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    for b in base {
        let dir = if b.join("conversations").is_dir() {
            b.join("conversations")
        } else {
            b
        };
        let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
        if !out.contains(&dir) {
            out.push(dir);
        }
    }
    out
}

/// The conversation roots of one private Gemini profile (`GEMINI_HOME` is the profile itself, not the home above it).
pub fn profile_roots(gemini_home: &Path) -> Vec<PathBuf> {
    conversation_roots(
        [
            "antigravity",
            "antigravity-cli",
            "antigravity-ide",
            "antigravity-backup",
        ]
        .iter()
        .map(|n| gemini_home.join(n))
        .chain(std::iter::once(
            gemini_home.join(".config").join("antigravity"),
        ))
        .collect(),
    )
}

/// The folders Antigravity keeps conversations in: `ANTIGRAVITY_DATA_DIR` (comma separated) or the CLI's, IDE's and
/// backup folders under `~/.gemini`, plus `~/.config/antigravity`; each one's `conversations` folder when it has one.
pub fn roots(home: &Path, env: Option<&str>) -> Vec<PathBuf> {
    let base: Vec<PathBuf> = match env.map(|v| {
        v.split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect::<Vec<_>>()
    }) {
        Some(v) if !v.is_empty() => v,
        _ => [
            "antigravity",
            "antigravity-cli",
            "antigravity-ide",
            "antigravity-backup",
        ]
        .iter()
        .map(|n| home.join(".gemini").join(n))
        .chain(std::iter::once(home.join(".config").join("antigravity")))
        .collect(),
    };
    conversation_roots(base)
}

/// Every `.db` under `dir`, in name order (symlinks are skipped, as T3 Code skips them).
pub fn stores_in(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        let mut names: Vec<_> = rd.flatten().collect();
        names.sort_by_key(|e| e.file_name());
        for e in names {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let p = e.path();
            if ft.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "db") {
                out.push(p);
            }
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A protobuf writer for the tests' stores.
    pub fn varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let b = (v & 127) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                return;
            }
            out.push(b | 128);
        }
    }
    pub fn int_field(k: u64, v: u64, out: &mut Vec<u8>) {
        varint(k * 8, out);
        varint(v, out);
    }
    pub fn bytes_field(k: u64, b: &[u8], out: &mut Vec<u8>) {
        varint(k * 8 + 2, out);
        varint(b.len() as u64, out);
        out.extend_from_slice(b);
    }

    /// A usage message: model id, input, output, cached input, and its response id (field 11).
    pub fn usage(model_id: u64, input: u64, output: u64, cached: u64, id: &str) -> Vec<u8> {
        let mut u = vec![];
        int_field(1, model_id, &mut u);
        int_field(2, input, &mut u);
        int_field(3, output, &mut u);
        int_field(5, cached, &mut u);
        if !id.is_empty() {
            bytes_field(11, id.as_bytes(), &mut u);
        }
        u
    }

    /// A step's metadata: its time (field 8: seconds), its model (field 24: id 1, name 12) and usage (field 9).
    pub fn step(secs: u64, model_id: u64, name: &str, usage: &[u8]) -> Vec<u8> {
        let (mut ts, mut model, mut s) = (vec![], vec![], vec![]);
        int_field(1, secs, &mut ts);
        int_field(1, model_id, &mut model);
        if !name.is_empty() {
            bytes_field(12, name.as_bytes(), &mut model);
        }
        bytes_field(8, &ts, &mut s);
        bytes_field(24, &model, &mut s);
        bytes_field(9, usage, &mut s);
        s
    }

    pub fn store(path: &Path, steps: &[Vec<u8>]) {
        let _ = std::fs::remove_file(path);
        let c = rusqlite::Connection::open(path).unwrap();
        c.execute_batch("CREATE TABLE steps(idx INTEGER PRIMARY KEY, metadata BLOB); CREATE TABLE gen_metadata(idx INTEGER PRIMARY KEY, data BLOB);").unwrap();
        for (i, s) in steps.iter().enumerate() {
            c.execute(
                "INSERT INTO steps(idx, metadata) VALUES(?1, ?2)",
                rusqlite::params![i as i64, s],
            )
            .unwrap();
        }
    }

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("seqs-agyu-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// One call written to two stores is one row (the larger count wins); a model named in one store names the same
    /// id in the other; an id no store names falls back to the known table; a summaries db is not a store.
    #[test]
    fn stores_merge_into_rows_and_learn_model_names() {
        let d = dir("merge");
        store(
            &d.join("a.db"),
            &[
                step(
                    1_795_000_000,
                    1035,
                    "Claude 4.6 Sonnet",
                    &usage(1035, 100, 20, 5, "r1"),
                ),
                step(1_795_000_100, 1035, "", &usage(1035, 7, 3, 0, "r2")),
            ],
        );
        store(
            &d.join("b.db"),
            &[
                step(1_795_000_000, 1035, "", &usage(1035, 100, 25, 5, "r1")),
                step(1_795_000_200, 246, "", &usage(246, 1, 1, 0, "")),
            ],
        );
        rusqlite::Connection::open(d.join("conversation_summaries.db"))
            .unwrap()
            .execute_batch("CREATE TABLE summaries(x)")
            .unwrap();
        let found = stores_in(&d);
        assert_eq!(found.len(), 3);
        let stores: Vec<Store> = found
            .iter()
            .filter_map(|p| read_store(p).unwrap())
            .collect();
        assert_eq!(stores.len(), 2, "the summaries db is skipped");
        let ev = events(stores, "default-antigravity", 0);
        assert_eq!(ev.len(), 3, "r1 once, r2, and the unnamed call: {ev:?}");
        let r1 = ev
            .iter()
            .find(|e| e.dedupe_key == "antigravity:11:r1")
            .expect("r1");
        assert_eq!(
            (r1.input, r1.output, r1.cache_read),
            (100, 25, 5),
            "the larger count"
        );
        assert_eq!(r1.model, "claude-sonnet-4-6");
        assert_eq!(
            ev.iter()
                .find(|e| e.dedupe_key == "antigravity:11:r2")
                .unwrap()
                .model,
            "claude-sonnet-4-6",
            "learned from a.db's name"
        );
        assert!(
            ev.iter().any(|e| e.model == "gemini-2.5-pro"),
            "the known table"
        );
        assert!(ev
            .iter()
            .all(|e| e.provider == "antigravity" && e.account_id == "default-antigravity"));
        assert_eq!(
            events(
                found
                    .iter()
                    .filter_map(|p| read_store(p).unwrap())
                    .collect(),
                "x",
                1_795_000_150_000
            )
            .len(),
            1,
            "since drops older rows"
        );
    }

    /// The bug: Antigravity turns never reached usage.db. One read fills it; a second with nothing changed adds none
    /// and opens no store; a new turn in a store lands on the next read.
    #[test]
    fn ingest_reads_stores_once_and_again_when_they_change() {
        let d = dir("ingest");
        let conv = d.join("conversations");
        std::fs::create_dir_all(&conv).unwrap();
        store(
            &conv.join("s1.db"),
            &[step(1_795_000_000, 333, "", &usage(333, 10, 2, 0, "r1"))],
        );
        let u = crate::Usage::open(d.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap();
        assert_eq!(
            u.ingest_antigravity_stores("default-antigravity", std::slice::from_ref(&conv), 0)
                .unwrap(),
            1
        );
        assert_eq!(
            u.ingest_antigravity_stores("default-antigravity", std::slice::from_ref(&conv), 0)
                .unwrap(),
            0,
            "unchanged"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
        store(
            &conv.join("s1.db"),
            &[
                step(1_795_000_000, 333, "", &usage(333, 10, 2, 0, "r1")),
                step(1_795_000_500, 333, "", &usage(333, 4, 4, 0, "r2")),
            ],
        );
        assert_eq!(
            u.ingest_antigravity_stores("default-antigravity", std::slice::from_ref(&conv), 0)
                .unwrap(),
            1,
            "only the new turn"
        );
        let ev = u.events(0, None).unwrap();
        assert_eq!(ev.len(), 2);
        assert!(
            ev.iter()
                .all(|e| e.provider == "antigravity" && e.cost_usd.is_some()),
            "priced: {ev:?}"
        );
        assert_eq!(
            roots(&d, Some(&format!("{}, ", d.display()))),
            vec![std::fs::canonicalize(&conv).unwrap()],
            "a data dir's conversations folder"
        );
    }

    /// Nova-held Antigravity accounts are private Gemini profiles (`<data>/accounts/<account>` as `GEMINI_HOME`).
    /// Their conversation stores land in usage even when the caller also passes the person's default CLI roots.
    #[test]
    fn ingest_includes_the_accounts_private_gemini_profile() {
        let d = dir("private-profile");
        let account = "acc_antigravity_work";
        let conv = d
            .join("accounts")
            .join(account)
            .join("antigravity-cli")
            .join("conversations");
        std::fs::create_dir_all(&conv).unwrap();
        store(
            &conv.join("s1.db"),
            &[step(1_795_000_000, 333, "", &usage(333, 10, 2, 0, "r1"))],
        );
        let u = crate::Usage::open(d.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap();
        assert_eq!(u.ingest_antigravity_stores(account, &[], 0).unwrap(), 1);
        let ev = u.events(0, None).unwrap();
        assert_eq!(ev.len(), 1);
        assert_eq!(ev[0].account_id, account);
    }

    #[test]
    fn names_and_rates_follow_t3() {
        assert_eq!(
            model_name("Claude 4.5 Sonnet (Thinking)"),
            "claude-sonnet-4-5-thinking"
        );
        assert_eq!(model_name("Gemini 3.1 Pro"), "gemini-3.1-pro");
        assert_eq!(rate_model("gemini-3.6-flash-high"), "gemini-3.6-flash");
        assert_eq!(rate_model("gemini-3-flash-agent"), "gemini-3.5-flash");
        assert!(
            concrete("gpt-oss-120b-medium")
                && !concrete("gemini-3-flash-a")
                && !concrete("model_placeholder")
        );
        assert!(fields(&[0x08]).is_err(), "a truncated varint is an error");
    }
}
