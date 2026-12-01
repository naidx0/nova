//! Searching the corpus: full-text ranking and, with an embedder, a cosine ranking, fused by reciprocal rank (k 60) as the
//! notes' recall does; filtered by the reader's tags in SQL; capped per document and by a token budget.
use super::store::CorpusStore;
use super::{tokens, Reader};
use crate::memembed::{cosine, Embedder, COSINE_FLOOR};
use rusqlite::{params_from_iter, types::Value, Result};
use std::collections::HashMap;

const RRF_K: f64 = 60.0;
/// Candidates each ranking contributes.
const CANDIDATES: usize = 50;
/// Chunks of one document in one answer.
const PER_DOC: usize = 2;
/// Bytes of a chunk shown in a hit: the rest is `read_doc`'s.
pub const HIT_CHARS: usize = 700;
/// What a hit costs besides its text (title, source, citation line).
const HIT_OVERHEAD: usize = 24;

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub doc_id: i64,
    pub chunk_id: i64,
    pub source: String,
    pub title: String,
    pub author: String,
    pub ts: i64,
    pub url: String,
    /// The document's summary (on its first hit only, so a prompt does not repeat it).
    pub summary: String,
    pub text: String,
    pub score: f64,
    /// `words`, `meaning` or `words+meaning`: which ranking found it.
    pub why: &'static str,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// Ranked chunks left out because the budget was spent or their document already had its share.
    pub left_out: usize,
    /// Whether a vector ranking took part.
    pub semantic: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DocFull {
    pub id: i64,
    pub source: String,
    pub title: String,
    pub author: String,
    pub ts: i64,
    pub url: String,
    pub summary: String,
    pub text: String,
}

/// `?N, ?N+1 ...` for the reader's tags starting at placeholder `from`, and the matching clause.
fn acl_clause(reader: &Reader, from: usize) -> String {
    if reader.tags.is_empty() {
        return "d.acl=''".into();
    }
    let marks: Vec<String> = (0..reader.tags.len())
        .map(|i| format!("?{}", from + i))
        .collect();
    format!("(d.acl='' OR d.acl IN ({}))", marks.join(","))
}

fn tag_values(reader: &Reader) -> impl Iterator<Item = Value> + '_ {
    reader.tags.iter().map(|t| Value::Text(t.clone()))
}

impl CorpusStore {
    /// The best chunks for `query` that `reader` may read, at most `budget` tokens of them.
    pub fn search(
        &self,
        query: &str,
        reader: &Reader,
        embedder: Option<&dyn Embedder>,
        budget: usize,
    ) -> Result<Found> {
        let mut ranks: HashMap<i64, (f64, bool, bool)> = HashMap::new(); // chunk -> (rrf, words, meaning)
        if let Some(terms) = crate::recall::fts_terms(query) {
            // Candidates are capped per document in SQL: one long, repetitive document must not fill all of them.
            let sql = format!(
                "SELECT id FROM (SELECT id, ROW_NUMBER() OVER (PARTITION BY doc_id ORDER BY r) AS n, r FROM
                   (SELECT c.id AS id, c.doc_id AS doc_id, bm25(corpus_fts,4.0,1.0,2.0) AS r FROM corpus_fts
                    JOIN corpus_chunk c ON c.id=corpus_fts.rowid JOIN corpus_doc d ON d.id=c.doc_id
                    WHERE corpus_fts MATCH ?1 AND {}))
                 WHERE n<={PER_DOC} ORDER BY r LIMIT {CANDIDATES}",
                acl_clause(reader, 2)
            );
            let mut q = self.conn.prepare(&sql)?;
            let args = std::iter::once(Value::Text(terms)).chain(tag_values(reader));
            let ids: Vec<i64> = q
                .query_map(params_from_iter(args), |r| r.get(0))?
                .collect::<Result<_>>()?;
            for (i, id) in ids.into_iter().enumerate() {
                let e = ranks.entry(id).or_insert((0.0, false, false));
                e.0 += 1.0 / (RRF_K + i as f64 + 1.0);
                e.1 = true;
            }
        }
        let mut semantic = false;
        if let Some(x) = embedder {
            if let Some(qv) = x.embed(&[query.to_string()]).and_then(|mut v| v.pop()) {
                let floor = x.floor().max(COSINE_FLOOR);
                let sql = format!(
                    "SELECT v.chunk_id, c.doc_id, v.vec FROM corpus_vec v JOIN corpus_chunk c ON c.id=v.chunk_id
                     JOIN corpus_doc d ON d.id=c.doc_id WHERE v.model=?1 AND {}",
                    acl_clause(reader, 2)
                );
                let mut q = self.conn.prepare(&sql)?;
                let args =
                    std::iter::once(Value::Text(x.model().to_string())).chain(tag_values(reader));
                let rows: Vec<(i64, i64, Vec<u8>)> = q
                    .query_map(params_from_iter(args), |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                    })?
                    .collect::<Result<_>>()?;
                let mut scored: Vec<(i64, i64, f32)> = rows
                    .into_iter()
                    .filter_map(|(id, doc, b)| {
                        let v: Vec<f32> = b
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|c| f32::from_le_bytes(*c))
                            .collect();
                        let s = cosine(&qv, &v);
                        (s >= floor).then_some((id, doc, s))
                    })
                    .collect();
                crate::sort::by(&mut scored, &|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
                semantic = true;
                // At most PER_DOC candidates of one document, as the word ranking does.
                let mut per: HashMap<i64, usize> = HashMap::new();
                scored.retain(|(_, doc, _)| {
                    let n = per.entry(*doc).or_insert(0);
                    *n += 1;
                    *n <= PER_DOC
                });
                for (i, (id, _, _)) in scored.into_iter().take(CANDIDATES).enumerate() {
                    let e = ranks.entry(id).or_insert((0.0, false, false));
                    e.0 += 1.0 / (RRF_K + i as f64 + 1.0);
                    e.2 = true;
                }
            }
        }
        let mut order: Vec<(i64, (f64, bool, bool))> = ranks.into_iter().collect();
        crate::sort::by(&mut order, &|a, b| {
            b.1 .0.total_cmp(&a.1 .0).then(a.0.cmp(&b.0))
        });

        let mut found = Found {
            semantic,
            ..Found::default()
        };
        let mut spent = 0usize;
        let mut per_doc: HashMap<i64, usize> = HashMap::new();
        for (cid, (score, words, meaning)) in order {
            let (doc_id, source, title, author, ts, url, summary, text): (i64, String, String, String, i64, String, String, String) =
                self.conn.query_row(
                    "SELECT d.id, s.name, d.title, d.author, d.ts, d.url, d.summary, c.text FROM corpus_chunk c
                     JOIN corpus_doc d ON d.id=c.doc_id JOIN corpus_source s ON s.id=d.source_id WHERE c.id=?1",
                    [cid],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                            r.get(6)?,
                            r.get(7)?,
                        ))
                    },
                )?;
            let seen = per_doc.entry(doc_id).or_insert(0);
            if *seen >= PER_DOC {
                found.left_out += 1;
                continue;
            }
            let first = *seen == 0;
            let mut text = clip(&text, HIT_CHARS).to_string();
            let summary = if first { summary } else { String::new() };
            let mut cost = tokens(&text) + tokens(&summary) + tokens(&title) + HIT_OVERHEAD;
            if spent + cost > budget {
                if !found.hits.is_empty() {
                    found.left_out += 1;
                    continue;
                }
                // Always answer with something when anything matched: the first hit is cut to the budget.
                let room = budget
                    .saturating_sub(tokens(&title) + tokens(&summary) + HIT_OVERHEAD)
                    .max(1)
                    * 4;
                text = clip(&text, room).to_string();
                cost = budget;
            }
            *seen += 1;
            spent += cost;
            found.hits.push(Hit {
                doc_id,
                chunk_id: cid,
                source,
                title,
                author,
                ts,
                url,
                summary,
                text,
                score,
                why: match (words, meaning) {
                    (true, true) => "words+meaning",
                    (false, true) => "meaning",
                    _ => "words",
                },
            });
        }
        Ok(found)
    }

    /// A whole document, when `reader` may read it (the step after a hit's two lines).
    pub fn read_doc(&self, id: i64, reader: &Reader) -> Result<Option<DocFull>> {
        use rusqlite::OptionalExtension;
        let row = self
            .conn
            .query_row(
                "SELECT s.name, d.title, d.author, d.ts, d.url, d.summary, d.acl FROM corpus_doc d
                 JOIN corpus_source s ON s.id=d.source_id WHERE d.id=?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                    ))
                },
            )
            .optional()?;
        let Some((source, title, author, ts, url, summary, acl)) = row else {
            return Ok(None);
        };
        if !reader.may_read(&acl) {
            return Ok(None);
        }
        let mut q = self
            .conn
            .prepare("SELECT text FROM corpus_chunk WHERE doc_id=?1 ORDER BY part")?;
        let parts: Vec<String> = q.query_map([id], |r| r.get(0))?.collect::<Result<_>>()?;
        Ok(Some(DocFull {
            id,
            source,
            title,
            author,
            ts,
            url,
            summary,
            text: parts.join("\n"),
        }))
    }
}

fn clip(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}
