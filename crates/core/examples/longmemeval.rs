//! LongMemEval (Wu et al., ICLR 2025; `longmemeval_s_cleaned.json` from huggingface.co/datasets/xiaowu0162/longmemeval-cleaned)
//! run through Nova's layered memory, the store a turn reads. Retrieval only, no model called: per question a fresh
//! on-disk store gets the question's ~50 chat sessions, one entry per round (a user message and the reply after it,
//! cut to the entry limit), dated as the session was; then the question is recalled the way a turn recalls it.
//!
//! Reported, as the paper reports retrieval: session-level recall_any@k (an evidence session among the first k ranked
//! sessions), recall_all@k and NDCG@k, over the non-abstention questions. Two rankers over the same rounds: Nova's
//! (`mem_recall`: porter full text, match floor, newest-in-tie-band) and plain FTS5 bm25 with the same query words, the
//! paper's BM25 arm. Plus what a turn is actually handed (the 4 KB recall) and, for the 30 abstention questions, how
//! often anything is ranked in at all (the right answer there is nothing).
//!
//! With `--embed <cache file>` the semantic channel is on too: Ollama's `nomic-embed-text` at 127.0.0.1:11434 (the
//! app's own embedder, floor 0.42), each round's vector kept in the cache file so a second run embeds nothing new.
//!
//! `cargo run --release -p sequence-core --example longmemeval -- <json> [--limit N] [--out file.json] [--embed cache]`
use sequence_core::memlayers::{Layer, MemOpts, Place, Who};
use sequence_core::store::Store;
use sequence_core::sync::Mutex;
use serde::Deserialize;
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::sync::Arc;
use std::time::Instant;

/// The app's Ollama embedder (`seq-providers` embed_ollama.rs: model, floor, one POST to `/api/embed`), with a cache
/// of every vector by text so the 500 questions' shared sessions are embedded once.
struct Cached {
    cache: Mutex<(HashMap<u64, Vec<f32>>, std::fs::File)>,
    calls: Mutex<usize>,
}

fn hash(t: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    t.hash(&mut h);
    h.finish()
}

impl Cached {
    fn open(path: &str) -> Cached {
        let mut map = HashMap::new();
        if let Ok(b) = std::fs::read(path) {
            let mut i = 0;
            while i + 12 <= b.len() {
                let k = u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
                let n = u32::from_le_bytes(b[i + 8..i + 12].try_into().unwrap()) as usize;
                let end = i + 12 + n * 4;
                if end > b.len() {
                    break;
                }
                let v = b[i + 12..end]
                    .chunks(4)
                    .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
                    .collect();
                map.insert(k, v);
                i = end;
            }
        }
        let f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        Cached {
            cache: Mutex::new((map, f)),
            calls: Mutex::new(0),
        }
    }
    fn post(texts: &[String]) -> Option<Vec<Vec<f32>>> {
        let mut s = std::net::TcpStream::connect("127.0.0.1:11434").ok()?;
        s.set_read_timeout(Some(std::time::Duration::from_secs(120)))
            .ok()?;
        let body = json!({"model": "nomic-embed-text", "input": texts}).to_string();
        s.write_all(format!("POST /api/embed HTTP/1.0\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).ok()?;
        let mut raw = Vec::new();
        let _ = s.read_to_end(&mut raw);
        let text = String::from_utf8_lossy(&raw);
        let (_, body) = text.split_once("\r\n\r\n")?;
        let v: serde_json::Value = serde_json::from_str(body).ok()?;
        let list = v.get("embeddings")?.as_array()?;
        (list.len() == texts.len()).then(|| {
            list.iter()
                .map(|e| {
                    e.as_array()
                        .unwrap()
                        .iter()
                        .map(|n| n.as_f64().unwrap() as f32)
                        .collect()
                })
                .collect()
        })
    }
}

impl sequence_core::memembed::Embedder for Cached {
    fn model(&self) -> &str {
        "nomic-embed-text"
    }
    fn floor(&self) -> f32 {
        0.42
    }
    fn embed(&self, texts: &[String]) -> Option<Vec<Vec<f32>>> {
        let missing: Vec<String> = {
            let c = self.cache.lock().unwrap();
            texts
                .iter()
                .filter(|t| !c.0.contains_key(&hash(t)))
                .cloned()
                .collect()
        };
        if !missing.is_empty() {
            *self.calls.lock().unwrap() += 1;
            let got = Cached::post(&missing)?;
            let mut c = self.cache.lock().unwrap();
            for (t, v) in missing.iter().zip(got) {
                let mut rec = hash(t).to_le_bytes().to_vec();
                rec.extend((v.len() as u32).to_le_bytes());
                for x in &v {
                    rec.extend(x.to_le_bytes());
                }
                c.1.write_all(&rec).unwrap();
                c.0.insert(hash(t), v);
            }
        }
        let c = self.cache.lock().unwrap();
        texts.iter().map(|t| c.0.get(&hash(t)).cloned()).collect()
    }
}

#[derive(Deserialize)]
struct Turn {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct Question {
    question_id: String,
    question_type: String,
    question: String,
    #[serde(default)]
    question_date: String,
    #[serde(default)]
    answer: serde_json::Value,
    answer_session_ids: Vec<String>,
    haystack_dates: Vec<String>,
    haystack_session_ids: Vec<String>,
    haystack_sessions: Vec<Vec<Turn>>,
}

/// The entry limit is 2000 characters; a long round becomes several entries of the same session.
const PIECE: usize = 1900;
/// What a turn is handed: the 4 KB memory block (`recall::MEMORY_MAX_BYTES`), in tokens.
const TURN_TOKENS: usize = 1024;
const KS: [usize; 3] = [1, 5, 10];

/// "2023/05/20 (Sat) 02:21" as unix seconds (UTC); a date that does not parse keeps the write time.
fn when(d: &str) -> Option<i64> {
    let mut it = d
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty());
    let mut n = || it.next()?.parse::<i16>().ok();
    let (y, mo, da, h, mi) = (n()?, n()? as i8, n()? as i8, n()? as i8, n()? as i8);
    let t = jiff::civil::date(y, mo, da).at(h, mi, 0, 0);
    Some(
        t.to_zoned(jiff::tz::TimeZone::UTC)
            .ok()?
            .timestamp()
            .as_second(),
    )
}

fn rounds(s: &[Turn]) -> Vec<String> {
    let mut out = vec![];
    let mut i = 0;
    while i < s.len() {
        let mut r = format!("{}: {}", s[i].role, s[i].content);
        if s[i].role == "user" && s.get(i + 1).is_some_and(|t| t.role == "assistant") {
            r.push_str(&format!("\nassistant: {}", s[i + 1].content));
            i += 1;
        }
        i += 1;
        let chars: Vec<char> = r
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .collect();
        for c in chars.chunks(PIECE) {
            let p: String = c.iter().collect();
            if !p.trim().is_empty() {
                out.push(p);
            }
        }
    }
    out
}

/// Ranked entry ids to ranked distinct sessions.
fn sessions(ids: &[i64], of: &HashMap<i64, usize>) -> Vec<usize> {
    let mut v = vec![];
    for id in ids {
        if let Some(&s) = of.get(id) {
            if !v.contains(&s) {
                v.push(s);
            }
        }
    }
    v
}

#[derive(Default, Clone)]
struct Tally {
    n: usize,
    any: [f64; 3],
    all: [f64; 3],
    ndcg: [f64; 3],
}

impl Tally {
    fn add(&mut self, ranked: &[usize], gold: &[usize]) {
        self.n += 1;
        for (j, &k) in KS.iter().enumerate() {
            let top = &ranked[..ranked.len().min(k)];
            let hits = gold.iter().filter(|g| top.contains(g)).count();
            self.any[j] += (hits > 0) as u8 as f64;
            self.all[j] += (hits == gold.len()) as u8 as f64;
            let dcg: f64 = top
                .iter()
                .enumerate()
                .filter(|(_, s)| gold.contains(s))
                .map(|(i, _)| 1.0 / ((i + 2) as f64).log2())
                .sum();
            let ideal: f64 = (0..gold.len().min(k))
                .map(|i| 1.0 / ((i + 2) as f64).log2())
                .sum();
            self.ndcg[j] += if ideal > 0.0 { dcg / ideal } else { 0.0 };
        }
    }
    fn json(&self) -> serde_json::Value {
        let r = |a: &[f64; 3]| -> serde_json::Value {
            KS.iter()
                .zip(a)
                .map(|(k, v)| {
                    (
                        format!("@{k}"),
                        json!((v / self.n.max(1) as f64 * 1000.0).round() / 1000.0),
                    )
                })
                .collect::<serde_json::Map<_, _>>()
                .into()
        };
        json!({"n": self.n, "recall_any": r(&self.any), "recall_all": r(&self.all), "ndcg": r(&self.ndcg)})
    }
}

/// Plain FTS5 bm25 over the same rounds and the same query words: the baseline arm.
fn bm25(rows: &[(i64, String)], terms: &str) -> Vec<i64> {
    let c = rusqlite::Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE VIRTUAL TABLE f USING fts5(text, tokenize='porter unicode61');")
        .unwrap();
    {
        let mut ins = c
            .prepare("INSERT OR IGNORE INTO f(rowid, text) VALUES (?1, ?2)")
            .unwrap();
        for (id, t) in rows {
            ins.execute(rusqlite::params![id, t]).unwrap();
        }
    }
    let mut q = c
        .prepare("SELECT rowid FROM f WHERE f MATCH ?1 ORDER BY bm25(f) LIMIT 200")
        .unwrap();
    q.query_map([terms], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

/// The questions kept (every `stride`th, at most `limit`), read one at a time: `_M` is 2.7 GB and only the kept
/// questions stay in memory.
fn load(path: &str, stride: usize, limit: usize, offset: usize) -> Vec<Question> {
    struct Keep(usize, usize, usize);
    impl<'de> serde::de::Visitor<'de> for Keep {
        type Value = Vec<Question>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a list of questions")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> Result<Self::Value, A::Error> {
            let mut out = vec![];
            let mut i = 0;
            loop {
                if i >= self.2 && (i - self.2).is_multiple_of(self.0) && out.len() < self.1 {
                    match seq.next_element::<Question>()? {
                        Some(q) => out.push(q),
                        None => break,
                    }
                } else if seq.next_element::<serde::de::IgnoredAny>()?.is_none() {
                    break;
                }
                i += 1;
            }
            Ok(out)
        }
    }
    let mut de = serde_json::Deserializer::from_reader(std::io::BufReader::new(
        std::fs::File::open(path).unwrap(),
    ));
    serde::Deserializer::deserialize_seq(&mut de, Keep(stride, limit, offset)).unwrap()
}

/// `--serve`: the memory search a Pilot calls (`memory` search, `Store::mem_search`), over the stores `--keep` built.
/// One JSON line in per search, `{"id": question id, "query": words, "k": results, "skip": [entry ids already seen]}`,
/// one line out, `{"results": [{eid, date, text, evidence}], "ms": search time}`. The answer eval's agent arm
/// (scripts/evals/lme/answer.mjs) drives it.
fn serve(qs: &[Question], keep: &std::path::Path, embedder: Option<Arc<Cached>>) {
    let by: HashMap<&str, &Question> = qs.iter().map(|q| (q.question_id.as_str(), q)).collect();
    let me = Who::Person("me".into());
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    let mut line = String::new();
    while {
        line.clear();
        stdin.read_line(&mut line).unwrap_or(0) > 0
    } {
        let Ok(req) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let id = req["id"].as_str().unwrap_or_default();
        let query = req["query"].as_str().unwrap_or_default();
        let k = req["k"].as_u64().unwrap_or(10) as usize;
        let skip: Vec<i64> = req["skip"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_i64()).collect())
            .unwrap_or_default();
        let (Some(q), db) = (by.get(id), keep.join(format!("{id}.db"))) else {
            writeln!(out, "{}", json!({"error": "no such question"})).unwrap();
            continue;
        };
        let gold: Vec<usize> = q
            .answer_session_ids
            .iter()
            .filter_map(|g| q.haystack_session_ids.iter().position(|h| h == g))
            .collect();
        let s = Store::open(&db).unwrap();
        let ws = s.workspaces(None).unwrap().into_iter().next().unwrap().id;
        let place = Place::workspace(&ws);
        if let Some(x) = &embedder {
            s.mem_set_embedder(Some(x.clone()));
            s.mem_backfill_vectors(usize::MAX);
        }
        let c = rusqlite::Connection::open(&db).unwrap();
        let of: HashMap<i64, usize> = c
            .prepare("SELECT id, si FROM lme_of")
            .unwrap()
            .query_map([], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? as usize))
            })
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        let t = Instant::now();
        let found = s
            .mem_search_page(&me, &place, query, |e| !skip.contains(&e.id), k)
            .unwrap_or_default();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let results: Vec<serde_json::Value> = found
            .into_iter()
            .map(|(e, _)| {
                let si = of.get(&e.id).copied();
                json!({"eid": e.id, "date": si.and_then(|si| q.haystack_dates.get(si)),
                    "text": e.text, "evidence": si.is_some_and(|si| gold.contains(&si))})
            })
            .collect();
        writeln!(
            out,
            "{}",
            json!({"results": results, "ms": (ms * 10.0).round() / 10.0})
        )
        .unwrap();
        out.flush().unwrap();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args
        .first()
        .expect("usage: longmemeval <longmemeval_s_cleaned.json> [--limit N] [--out f]");
    let opt = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
    };
    let limit: usize = opt("--limit")
        .and_then(|v| v.parse().ok())
        .unwrap_or(usize::MAX);
    // Every Nth question (the file is grouped by type, so a stride samples every type).
    let stride: usize = opt("--stride")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
        .max(1);
    // `--offset N`: start the stride at question N, so a second sample (a held-out set) shares no question.
    let offset: usize = opt("--offset").and_then(|v| v.parse().ok()).unwrap_or(0);
    let started = Instant::now();
    let qs = load(path, stride, limit, offset);
    let tmp = tempfile::tempdir().unwrap();
    // `--keep DIR`: each question's built store stays in DIR (named by question id) and a later run reuses it, so a
    // ranking change is measured in minutes, not the 40 the `_M` ingest takes.
    let keep = opt("--keep").map(std::path::PathBuf::from);
    if let Some(k) = &keep {
        std::fs::create_dir_all(k).unwrap();
    }
    let dir = keep.clone().unwrap_or_else(|| tmp.path().to_path_buf());
    // `--dump f.jsonl`: per question, the five rounds Nova ranks first with their session dates, for an answer eval.
    let mut dump = opt("--dump").map(|f| std::fs::File::create(f).unwrap());
    // `--dump-k N`: how many ranked rounds each dumped question carries (5 by default).
    let dump_k: usize = opt("--dump-k").and_then(|v| v.parse().ok()).unwrap_or(5);
    // `--ranks f.jsonl`: per answerable question, where each evidence session lands in Nova's session order (0 is
    // first; absent when nothing of it matched), to read the misses.
    let mut ranks = opt("--ranks").map(|f| std::fs::File::create(f).unwrap());
    let embedder: Option<Arc<Cached>> = opt("--embed").map(|p| Arc::new(Cached::open(p)));
    if args.iter().any(|a| a == "--serve") {
        let keep = keep.expect("--serve reads the stores --keep built");
        eprintln!("serving {} questions", qs.len());
        return serve(&qs, &keep, embedder);
    }
    let me = Who::Person("me".into());
    let (mut nova, mut plain, mut turn) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    // The same rankings with k counted in rounds (entries), not distinct sessions: the stricter reading of @k.
    let (mut nova_r, mut plain_r) = (BTreeMap::new(), BTreeMap::new());
    let (mut abs_n, mut abs_ranked, mut abs_given) = (0, 0, 0);
    let mut recall_ms = vec![];
    let mut turn_ms = vec![];
    let mut entries = 0usize;
    for (qi, q) in qs.iter().take(limit).enumerate() {
        let db = dir.join(format!("{}.db", q.question_id));
        let built = keep.is_some() && db.exists();
        let s = Store::open(&db).unwrap();
        let ws = match built {
            true => s.workspaces(None).unwrap().into_iter().next().unwrap().id,
            false => s.create_workspace("LongMemEval", "me").unwrap().id,
        };
        let place = Place::workspace(&ws);
        let mut of: HashMap<i64, usize> = HashMap::new();
        let mut dated: Vec<(i64, i64)> = vec![];
        let mut rows: Vec<(i64, String)> = vec![];
        if built {
            let c = rusqlite::Connection::open(&db).unwrap();
            let mut st = c
                .prepare("SELECT o.id, o.si, e.text FROM lme_of o JOIN mem_entries e ON e.id=o.id ORDER BY o.id")
                .unwrap();
            for r in st
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })
                .unwrap()
            {
                let (id, si, t) = r.unwrap();
                of.insert(id, si as usize);
                rows.push((id, t));
            }
        }
        for (si, sess) in q.haystack_sessions.iter().enumerate().filter(|_| !built) {
            let at = q.haystack_dates.get(si).and_then(|d| when(d));
            for r in rounds(sess) {
                match s.mem_remember(&me, &place, Layer::Person, &r, &MemOpts::default()) {
                    Ok(e) => {
                        of.insert(e.id, si);
                        if let Some(at) = at {
                            dated.push((e.id, at));
                        }
                        rows.push((e.id, r));
                    }
                    Err(e) => eprintln!("{}: skipped a round: {e}", q.question_id),
                }
            }
        }
        entries += rows.len();
        drop(s);
        if !built {
            // Date each entry as its session was, so newer-wins sees the history's own order.
            let c = rusqlite::Connection::open(&db).unwrap();
            let tx = c.unchecked_transaction().unwrap();
            for (id, at) in &dated {
                tx.execute(
                    "UPDATE mem_entries SET created_at=?2, updated_at=?2 WHERE id=?1",
                    [id, at],
                )
                .unwrap();
            }
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS lme_of(id INTEGER PRIMARY KEY, si INTEGER NOT NULL)",
            )
            .unwrap();
            for (id, si) in &of {
                tx.execute(
                    "INSERT OR REPLACE INTO lme_of(id, si) VALUES (?1, ?2)",
                    [*id, *si as i64],
                )
                .unwrap();
            }
            tx.commit().unwrap();
        }
        let s = Store::open(&db).unwrap();
        if let Some(x) = &embedder {
            s.mem_set_embedder(Some(x.clone()));
            s.mem_backfill_vectors(usize::MAX);
        }
        let gold: Vec<usize> = q
            .answer_session_ids
            .iter()
            .filter_map(|g| q.haystack_session_ids.iter().position(|h| h == g))
            .collect();
        let t = Instant::now();
        let r = s.mem_recall(&me, &place, &q.question, 1 << 30).unwrap();
        recall_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        // What a turn pays: the 4 KB recall (the unlimited one above loads every entry's text and counts each used).
        let t = Instant::now();
        let given = s.mem_recall(&me, &place, &q.question, TURN_TOKENS).unwrap();
        turn_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        if let Some(f) = dump.as_mut() {
            let text: HashMap<i64, &String> = rows.iter().map(|(id, t)| (*id, t)).collect();
            let top: Vec<serde_json::Value> = r
                .matched
                .iter()
                .take(dump_k)
                .map(|id| {
                    let si = of[id];
                    json!({"eid": id, "date": q.haystack_dates.get(si), "text": text.get(id), "evidence": gold.contains(&si)})
                })
                .collect();
            let line = json!({"id": q.question_id, "type": q.question_type, "question": q.question,
                "question_date": q.question_date, "answer": q.answer, "top": top});
            writeln!(f, "{line}").unwrap();
        }
        let given_ranked: Vec<i64> = given
            .picked
            .iter()
            .map(|p| p.entry.id)
            .filter(|id| r.matched.contains(id))
            .collect();
        if let Some(f) = ranks.as_mut().filter(|_| !gold.is_empty()) {
            let order = sessions(&r.matched, &of);
            let at: Vec<Option<usize>> = gold
                .iter()
                .map(|g| order.iter().position(|s| s == g))
                .collect();
            let line = json!({"id": q.question_id, "type": q.question_type, "question": q.question,
                "answer": q.answer, "gold_rank": at, "matched_sessions": order.len()});
            writeln!(f, "{line}").unwrap();
        }
        if q.question_id.ends_with("_abs") {
            abs_n += 1;
            abs_ranked += (!r.matched.is_empty()) as usize;
            abs_given += (!given_ranked.is_empty()) as usize;
        } else if !gold.is_empty() {
            let ty = q.question_type.clone();
            nova.entry(ty.clone())
                .or_insert_with(Tally::default)
                .add(&sessions(&r.matched, &of), &gold);
            let per_round = |ids: &[i64]| -> Vec<usize> {
                ids.iter().filter_map(|id| of.get(id).copied()).collect()
            };
            nova_r
                .entry(ty.clone())
                .or_insert_with(Tally::default)
                .add(&per_round(&r.matched), &gold);
            let terms = sequence_core::recall::fts_terms(&q.question).unwrap_or_default();
            let pb = if terms.is_empty() {
                vec![]
            } else {
                bm25(&rows, &terms)
            };
            plain
                .entry(ty.clone())
                .or_insert_with(Tally::default)
                .add(&sessions(&pb, &of), &gold);
            plain_r
                .entry(ty.clone())
                .or_insert_with(Tally::default)
                .add(&per_round(&pb), &gold);
            let t = turn.entry(ty).or_insert((0usize, 0usize));
            t.0 += 1;
            t.1 += gold
                .iter()
                .any(|g| sessions(&given_ranked, &of).contains(g)) as usize;
        }
        drop(s);
        if keep.is_none() {
            let _ = std::fs::remove_file(&db);
        }
        if (qi + 1) % 25 == 0 {
            eprintln!(
                "{} questions, {:.0} s",
                qi + 1,
                started.elapsed().as_secs_f64()
            );
        }
    }
    let total = |m: &BTreeMap<String, Tally>| {
        let mut all = Tally::default();
        for t in m.values() {
            all.n += t.n;
            for j in 0..3 {
                all.any[j] += t.any[j];
                all.all[j] += t.all[j];
                all.ndcg[j] += t.ndcg[j];
            }
        }
        all
    };
    recall_ms.sort_by(|a, b| a.total_cmp(b));
    turn_ms.sort_by(|a, b| a.total_cmp(b));
    let at = |v: &[f64], p: f64| {
        v.get(((v.len() as f64 * p).ceil() as usize).saturating_sub(1))
            .copied()
            .unwrap_or(0.0)
    };
    let pct = |p: f64| at(&recall_ms, p);
    let tpct = |p: f64| (at(&turn_ms, p) * 10.0).round() / 10.0;
    let (tn, th) = turn.values().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    let out = json!({
        "dataset": "longmemeval_s_cleaned",
        "questions": qs.len().min(limit),
        "entries_per_question": entries / qs.len().min(limit).max(1),
        "nova": {"all": total(&nova).json(), "by_type": nova.iter().map(|(k, v)| (k.clone(), v.json())).collect::<serde_json::Map<_, _>>()},
        "plain_bm25": {"all": total(&plain).json(), "by_type": plain.iter().map(|(k, v)| (k.clone(), v.json())).collect::<serde_json::Map<_, _>>()},
        "nova_k_in_rounds": total(&nova_r).json(),
        "plain_bm25_k_in_rounds": total(&plain_r).json(),
        "turn_4kb": {"n": tn, "evidence_given": th, "by_type": turn.iter().map(|(k, v)| (k.clone(), json!({"n": v.0, "evidence_given": v.1}))).collect::<serde_json::Map<_, _>>()},
        "abstention": {"n": abs_n, "anything_ranked": abs_ranked, "ranked_entry_given": abs_given},
        "recall_ms": {"p50": (pct(0.5) * 10.0).round() / 10.0, "p95": (pct(0.95) * 10.0).round() / 10.0},
        "turn_ms": {"p50": tpct(0.5), "p95": tpct(0.95)},
        "semantic": embedder.is_some(),
        "wall_s": started.elapsed().as_secs_f64().round(),
    });
    let text = serde_json::to_string_pretty(&out).unwrap();
    if let Some(f) = opt("--out") {
        std::fs::write(f, &text).unwrap();
    }
    println!("{text}");
}
