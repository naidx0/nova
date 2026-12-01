//! A short summary and a gloss for every document, written once after it is stored.
//!
//! The **gloss** is the other words someone might search the document with (the vocabulary bridge the notes' aliases
//! are); it goes into the full-text index as its own column. The **summary** is what a result shows first, so an agent
//! reads two lines before it asks for a whole meeting. The writer is a [`Summarizer`] given in: the person's own model
//! behind a provider, or [`Extractive`], which needs none.
use super::store::CorpusStore;
use crate::proof::redact_secrets;
use rusqlite::{params, Result};

/// Bytes of a document's text a summarizer is given: its start and its end when it is longer.
pub const INPUT_MAX: usize = 24_000;
pub const SUMMARY_MAX: usize = 480;
pub const GLOSS_MAX: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub gloss: String,
    pub summary: String,
}

pub trait Summarizer {
    /// `None` when the writer cannot now (not running, over its cap): the document stays unsummarized for a later call.
    fn summarize(&self, title: &str, text: &str) -> Option<Summary>;
}

/// The first writer that answers: a model when it is running, [`Extractive`] when it is not or could not.
pub struct Or<A, B>(pub A, pub B);

impl<A: Summarizer, B: Summarizer> Summarizer for Or<A, B> {
    fn summarize(&self, title: &str, text: &str) -> Option<Summary> {
        self.0
            .summarize(title, text)
            .or_else(|| self.1.summarize(title, text))
    }
}

/// No model: the first lines as the summary, the commonest long words as the gloss.
pub struct Extractive;

impl Summarizer for Extractive {
    fn summarize(&self, title: &str, text: &str) -> Option<Summary> {
        let mut summary = String::new();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if summary.len() + line.len() + 1 > SUMMARY_MAX {
                if summary.is_empty() {
                    summary = clip(line, SUMMARY_MAX).to_string();
                }
                break;
            }
            if !summary.is_empty() {
                summary.push(' ');
            }
            summary.push_str(line);
        }
        let mut counts: Vec<(String, usize)> = vec![];
        let title_words: Vec<String> = words(title);
        for w in words(text) {
            if w.chars().count() < 5 || crate::recall::is_stop_word(&w) || title_words.contains(&w)
            {
                continue;
            }
            match counts.iter_mut().find(|(k, _)| *k == w) {
                Some((_, n)) => *n += 1,
                None => counts.push((w, 1)),
            }
        }
        crate::sort::by(&mut counts, &|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let gloss = counts
            .into_iter()
            .take(8)
            .map(|(w, _)| w)
            .collect::<Vec<_>>()
            .join(" ");
        Some(Summary { gloss, summary })
    }
}

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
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

impl CorpusStore {
    /// Summarize up to `limit` documents that have none. Returns how many were written.
    pub fn summarize_pending(&mut self, s: &dyn Summarizer, limit: usize) -> Result<usize> {
        let docs: Vec<(i64, String)> = {
            let mut q = self.conn.prepare(
                "SELECT id, title FROM corpus_doc WHERE summarized=0 ORDER BY id LIMIT ?1",
            )?;
            let rows = q.query_map([limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<Result<_>>()?
        };
        let mut n = 0;
        for (id, title) in docs {
            let chunks: Vec<(i64, String)> = {
                let mut q = self
                    .conn
                    .prepare("SELECT id, text FROM corpus_chunk WHERE doc_id=?1 ORDER BY part")?;
                let rows = q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<Result<_>>()?
            };
            let full = chunks
                .iter()
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let input = if full.len() <= INPUT_MAX {
                full
            } else {
                let half = INPUT_MAX / 2;
                let head = clip(&full, half).to_string();
                let mut start = full.len() - half;
                while !full.is_char_boundary(start) {
                    start += 1;
                }
                format!("{head}\n...\n{}", &full[start..])
            };
            let Some(sum) = s.summarize(&title, &input) else {
                continue;
            };
            let gloss = clip(&redact_secrets(sum.gloss.trim()), GLOSS_MAX).to_string();
            let summary = clip(&redact_secrets(sum.summary.trim()), SUMMARY_MAX).to_string();
            let tx = self.conn.transaction()?;
            tx.execute(
                "UPDATE corpus_doc SET gloss=?2, summary=?3, summarized=1 WHERE id=?1",
                params![id, gloss, summary],
            )?;
            for (cid, text) in &chunks {
                tx.execute("DELETE FROM corpus_fts WHERE rowid=?1", [cid])?;
                tx.execute(
                    "INSERT INTO corpus_fts(rowid,title,text,gloss) VALUES(?1,?2,?3,?4)",
                    params![cid, title, text, gloss],
                )?;
            }
            tx.commit()?;
            n += 1;
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extractive_takes_the_first_lines_and_the_commonest_long_words() {
        let t = "We agreed the pricing tiers.\nPricing for enterprise stays; pricing review in March.\nBudget is open.";
        let s = Extractive.summarize("Q3 planning", t).unwrap();
        assert!(s.summary.starts_with("We agreed the pricing tiers."));
        assert!(s.gloss.starts_with("pricing"), "{}", s.gloss);
        assert!(
            !s.gloss.contains("planning"),
            "title words are not repeated"
        );
    }

    struct Never;
    impl Summarizer for Never {
        fn summarize(&self, _: &str, _: &str) -> Option<Summary> {
            None
        }
    }

    #[test]
    fn or_uses_the_first_that_answers() {
        let s = Or(Extractive, Never).summarize("t", "first line").unwrap();
        assert_eq!(s.summary, "first line");
        let s = Or(Never, Extractive).summarize("t", "first line").unwrap();
        assert_eq!(
            s.summary, "first line",
            "the fallback writes when the model cannot"
        );
        assert_eq!(Or(Never, Never).summarize("t", "x"), None);
    }

    #[test]
    fn a_summary_never_exceeds_its_cap_even_for_one_huge_line() {
        let s = Extractive.summarize("t", &"x".repeat(5000)).unwrap();
        assert!(s.summary.len() <= SUMMARY_MAX);
    }
}
