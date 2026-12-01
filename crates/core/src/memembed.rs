//! The semantic channel of the layered memory (brain plan slice 1, `~/dev/lanes/brain-plan.md`): an [`Embedder`]
//! turns entry text into a vector, `mem_vec` keeps one vector per entry uid and model (f32 little-endian bytes), and
//! [`crate::memlayers::Store::mem_recall`] fuses the full-text ranking with a cosine ranking over the vectors of the
//! entries the seat may read (reciprocal rank fusion, k 60). With no embedder set nothing is stored and the recall is
//! exactly the lexical one.
use crate::memlayers::MemEntry;
use crate::store::{now, Store};
use rusqlite::params;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, Weak};

/// What turns texts into vectors. `embed` returns `None` when the model cannot (it is not running): a write then
/// keeps the entry without a vector and never fails, and a recall ranks by words alone.
pub trait Embedder: Send + Sync {
    /// The model's name: vectors are keyed under it, so two models never read each other's.
    fn model(&self) -> &str;
    /// One vector per text, in order, or `None` when the model cannot embed now.
    fn embed(&self, texts: &[String]) -> Option<Vec<Vec<f32>>>;
    /// The cosine a match must reach to rank with this model. Models differ: a measured `nomic-embed-text` scores
    /// unrelated text up to 0.39 and its real matches from 0.44, so the default is too low for it.
    fn floor(&self) -> f32 {
        COSINE_FLOOR
    }
}

/// The cosine a vector match must reach to rank: below it a recall abstains, as an unrelated query should.
pub const COSINE_FLOOR: f32 = 0.3;
/// The reciprocal-rank-fusion constant.
const RRF_K: f64 = 60.0;

/// The store's own extension point would live on `Store`, which this slice does not own; so the embedder hangs off
/// the store's worker fence instead: a heap cell a move of the store never relocates and no two live stores share. A
/// dropped store leaves a dead entry, which the weak mark reports, so a new store reusing the address never inherits
/// an embedder it did not set (the dead entry goes on that read).
/// A store's embedder and the vectors it has decoded so far.
pub(crate) type EmbedderAndVectors = (Arc<dyn Embedder>, Arc<Mutex<Vectors>>);
type Embedders = BTreeMap<
    usize,
    (
        Weak<Mutex<HashSet<i64>>>,
        Arc<dyn Embedder>,
        Arc<Mutex<Vectors>>,
    ),
>;

/// A store's decoded vectors under one model, by uid, each with the stamp it was read at: the `mem_vec` rowid and the
/// vector's first 16 bytes. A re-embed is an `INSERT OR REPLACE`, a new row that can reuse the old rowid when it was the
/// newest, so the stamp also carries the bytes. A turn reads only the stamps and decodes just the vectors that are new
/// or changed. Before this, every turn decoded every vector: at 3,725 notes, 11.4 MB per turn and a 126 ms p95.
type Stamp = (i64, Vec<u8>);

#[derive(Default)]
pub(crate) struct Vectors {
    model: String,
    by_uid: HashMap<String, (Stamp, Vec<f32>)>,
}

static EMBEDDERS: Mutex<Embedders> = Mutex::new(BTreeMap::new());

fn embedders() -> std::sync::MutexGuard<'static, Embedders> {
    EMBEDDERS.lock().unwrap_or_else(|e| e.into_inner())
}

impl Store {
    /// Give this store an embedder for the semantic channel of [`Store::mem_recall`], or `None` to switch it off:
    /// writes then keep no vector and the recall is exactly the lexical one.
    pub fn mem_set_embedder(&self, embedder: Option<Arc<dyn Embedder>>) {
        let key = Arc::as_ptr(&self.workers) as usize;
        let mut map = embedders();
        match embedder {
            Some(e) => {
                map.insert(key, (Arc::downgrade(&self.workers), e, Arc::default()));
            }
            None => {
                map.remove(&key);
            }
        }
    }

    /// The embedder set on this store. The weak mark is the entry's owner check: a dropped store's key can collide
    /// with a new store's by address reuse, and only the live weak knows which is real.
    pub(crate) fn embedder(&self) -> Option<Arc<dyn Embedder>> {
        self.embedder_and_vectors().map(|(e, _)| e)
    }

    /// The embedder set on this store and its vector cache ([`Vectors`]), under the same owner check.
    pub(crate) fn embedder_and_vectors(&self) -> Option<EmbedderAndVectors> {
        let key = Arc::as_ptr(&self.workers) as usize;
        let mut map = embedders();
        match map.get(&key) {
            Some((alive, e, v)) if alive.upgrade().is_some() => Some((e.clone(), v.clone())),
            Some(_) => {
                map.remove(&key);
                None
            }
            None => None,
        }
    }

    /// Embed up to `limit` live entries that have no vector under the embedder's model, one `embed` call per batch
    /// of 16; a model that gives nothing ends the run early. Returns how many got a vector (0 with no embedder).
    /// Only `mem_vec` is written: the backfill marks no entry changed.
    pub fn mem_backfill_vectors(&self, limit: usize) -> usize {
        let Some(x) = self.embedder() else {
            return 0;
        };
        // Live as `mem_visible` reads it, at any seat: undeleted, unsuperseded, unexpired; the seat's own filter
        // still applies at recall, so a vector here never leaks an entry the reader may not see.
        let Ok(mut st) = self.conn.prepare(
            "SELECT uid, text FROM mem_entries WHERE deleted_at IS NULL AND superseded_by IS NULL
             AND (valid_until IS NULL OR valid_until > ?1)
             AND uid NOT IN (SELECT uid FROM mem_vec WHERE model=?2)
             ORDER BY id LIMIT ?3",
        ) else {
            return 0;
        };
        let rows: Vec<(String, String)> = st
            .query_map(params![now(), x.model(), limit as i64], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .map(|m| m.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();
        let mut done = 0;
        for chunk in rows.chunks(16) {
            let texts: Vec<String> = chunk.iter().map(|(_, t)| t.clone()).collect();
            let Some(vecs) = x.embed(&texts) else {
                break;
            };
            for ((uid, _), v) in chunk.iter().zip(vecs) {
                done += self
                    .conn
                    .execute(
                        "INSERT OR REPLACE INTO mem_vec(uid,model,dim,vec) VALUES(?1,?2,?3,?4)",
                        params![uid, x.model(), v.len() as i64, to_bytes(&v)],
                    )
                    .is_ok() as usize;
            }
        }
        done
    }
}

/// A vector as `mem_vec` stores it: f32 little-endian bytes.
pub(crate) fn to_bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|f| f.to_le_bytes()).collect()
}

/// The vector a `mem_vec` blob holds (trailing bytes not a whole f32 are dropped).
pub(crate) fn from_bytes(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect()
}

/// The cosine between two vectors of one dimension; a zero vector counts as unrelated.
pub(crate) fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let (mut dot, mut na, mut nb) = (0.0f64, 0.0f64, 0.0f64);
    for (x, y) in a.iter().zip(b) {
        dot += *x as f64 * (*y as f64);
        na += *x as f64 * (*x as f64);
        nb += *y as f64 * (*y as f64);
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        (dot / (na.sqrt() * nb.sqrt())) as f32
    }
}

/// Embed `e`'s text and keep the vector under its uid and the model's name, best effort: a model that gives no
/// vector or a store that refuses leaves the entry without one, never an error.
pub(crate) fn embed_entry(conn: &rusqlite::Connection, x: &dyn Embedder, e: &MemEntry) {
    let Some(v) = x
        .embed(std::slice::from_ref(&e.text))
        .and_then(|v| v.into_iter().next())
    else {
        return;
    };
    let _ = conn.execute(
        "INSERT OR REPLACE INTO mem_vec(uid,model,dim,vec) VALUES(?1,?2,?3,?4)",
        params![e.uid, x.model(), v.len() as i64, to_bytes(&v)],
    );
}

/// Calls `f` with each of `uids`' stored vectors under `model`, from `cache`: the (uid, stamp) pairs are read every
/// time, and a vector is decoded only when its uid is new to the cache or its stamp moved. Entries gone from the table
/// leave the cache.
pub(crate) fn with_vectors(
    conn: &rusqlite::Connection,
    cache: &Mutex<Vectors>,
    model: &str,
    uids: &HashSet<&str>,
    mut f: impl FnMut(&str, &[f32]),
) -> Result<(), String> {
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    if c.model != model {
        *c = Vectors {
            model: model.to_string(),
            by_uid: HashMap::new(),
        };
    }
    let mut st = conn
        .prepare_cached("SELECT uid, rowid, substr(vec, 1, 16) FROM mem_vec WHERE model=?1")
        .map_err(|e| e.to_string())?;
    let now: HashMap<String, Stamp> = st
        .query_map([model], |r| {
            Ok((
                r.get::<_, String>(0)?,
                (r.get::<_, i64>(1)?, r.get::<_, Vec<u8>>(2)?),
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<_>>()
        .map_err(|e| e.to_string())?;
    c.by_uid.retain(|uid, (row, _)| now.get(uid) == Some(row));
    let need: Vec<(&str, &Stamp)> = uids
        .iter()
        .filter_map(|u| now.get(*u).map(|row| (*u, row)))
        .filter(|(u, _)| !c.by_uid.contains_key(*u))
        .collect();
    if !need.is_empty() {
        let want: HashSet<&str> = need.iter().map(|(u, _)| *u).collect();
        let got = vectors(conn, model, &want)?;
        for (u, row) in need {
            if let Some(v) = got.get(u) {
                c.by_uid.insert(u.to_string(), (row.clone(), v.clone()));
            }
        }
    }
    for u in uids {
        if let Some((_, v)) = c.by_uid.get(*u) {
            f(u, v);
        }
    }
    Ok(())
}

/// The stored vectors of `uids` under `model`, by uid. Chunks of 500 stay under SQLite's variable cap.
pub(crate) fn vectors(
    conn: &rusqlite::Connection,
    model: &str,
    uids: &HashSet<&str>,
) -> Result<HashMap<String, Vec<f32>>, String> {
    let mut out = HashMap::new();
    let uids: Vec<&str> = uids.iter().copied().collect();
    for chunk in uids.chunks(500) {
        let marks = (2..=chunk.len() + 1)
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let mut st = conn
            .prepare(&format!(
                "SELECT uid, vec FROM mem_vec WHERE model=?1 AND uid IN ({marks})"
            ))
            .map_err(|e| e.to_string())?;
        let mut args: Vec<rusqlite::types::Value> = vec![model.to_string().into()];
        args.extend(chunk.iter().map(|u| (*u).to_string().into()));
        for r in st
            .query_map(rusqlite::params_from_iter(args), |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
            })
            .map_err(|e| e.to_string())?
        {
            let (uid, blob) = r.map_err(|e: rusqlite::Error| e.to_string())?;
            out.insert(uid, from_bytes(&blob));
        }
    }
    Ok(out)
}

/// Reciprocal rank fusion ([`RRF_K`]) over the word ranking and the meaning ranking: an entry scores 1/(k + rank)
/// in each list that holds it (ranks are 1-based); the fused order is by score, then the better single rank, then
/// the id, so the order is deterministic.
pub(crate) fn fuse(words: &[i64], meaning: &[i64]) -> Vec<i64> {
    let mut score: HashMap<i64, (f64, usize)> = HashMap::new();
    for list in [words, meaning] {
        for (i, id) in list.iter().enumerate() {
            let e = score.entry(*id).or_insert((0.0, usize::MAX));
            e.0 += 1.0 / (RRF_K + (i + 1) as f64);
            e.1 = e.1.min(i);
        }
    }
    let mut ids: Vec<i64> = score.keys().copied().collect();
    crate::sort::by(&mut ids, &|a, b| {
        let (sa, ra) = score[a];
        let (sb, rb) = score[b];
        sb.total_cmp(&sa).then(ra.cmp(&rb)).then(a.cmp(b))
    });
    ids
}
