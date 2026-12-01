//! The corpus's brute-force floor at company size: 12,000 documents (tens of thousands of chunks — the order of a
//! real wiki + Slack export + transcripts dump). It measures word search (FTS5) and meaning search (every chunk's
//! vector scored per query — the scan a future ANN index would replace) and ratchets both against a generous bound,
//! so a regression shows before an index is ever needed. The numbers print in the run's output for the plan's record.
use sequence_core::corpus::{Adapter, CorpusStore, Document, Pull, Reader};
use sequence_core::memembed::Embedder;
use std::time::Instant;

/// Words of one concept share a dimension — same deterministic table as `corpus_search.rs`.
struct Concepts;
const CONCEPTS: &[&[&str]] = &[
    &["ship", "deploy", "release", "live", "production"],
    &["vacation", "leave", "holiday", "pto", "days"],
    &["salary", "pay", "compensation", "raise", "bonus"],
    &["layoffs", "redundancies", "cuts"],
];
impl Embedder for Concepts {
    fn model(&self) -> &str {
        "concepts"
    }
    fn embed(&self, texts: &[String]) -> Option<Vec<Vec<f32>>> {
        Some(
            texts
                .iter()
                .map(|t| {
                    let lower = t.to_lowercase();
                    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).collect();
                    let mut v: Vec<f32> = CONCEPTS
                        .iter()
                        .map(|c| words.iter().filter(|w| c.contains(w)).count() as f32)
                        .collect();
                    v.push(0.01);
                    v
                })
                .collect(),
        )
    }
    fn floor(&self) -> f32 {
        0.5
    }
}

struct Docs(Vec<Document>);
impl Adapter for Docs {
    fn kind(&self) -> &'static str {
        "test"
    }
    fn pull(&self, _: &str) -> Result<Pull, String> {
        Ok(Pull {
            docs: self.0.clone(),
            cursor: String::new(),
            more: false,
        })
    }
}

/// 12,000 documents of ~8 KB each with one needle phrase in 3 of them — tens of thousands of chunks, a real
/// company's dump size (wiki + Slack export + meeting transcripts combined).
fn corpus() -> Vec<Document> {
    let filler = "team meeting notes budget planning release roadmap review";
    (0..12_000)
        .map(|i| {
            let mut text = String::with_capacity(8600);
            for j in 0..24 {
                text.push_str(filler);
                text.push_str(&format!(" topic{i} point{j}. "));
            }
            if i % 4000 == 1 {
                text.push_str(" the refund window becomes ten days for annual plans.");
            }
            Document {
                ext_id: format!("d{i}"),
                title: format!("Notes {i}"),
                author: String::new(),
                ts: 0,
                url: String::new(),
                acl: String::new(),
                text,
            }
        })
        .collect()
}

#[test]
fn brute_force_search_at_company_size_stays_interactive() {
    let mut s = CorpusStore::memory().unwrap();
    s.sync(&Docs(corpus()), "src", "", "", 1).unwrap();
    while s.embed_pending(&Concepts, 32).unwrap() > 0 {}
    let chunks = s.counts().unwrap().2;
    eprintln!("corpus-scale chunks={chunks}");

    let me = Reader::default();
    let q = "refund window becomes ten days";
    // 20 word searches, 10 meaning scans — medians printed for the record.
    let mut words = vec![];
    let mut last_words = None;
    for _ in 0..20 {
        let t = Instant::now();
        last_words = Some(s.search(q, &me, None, 1500).unwrap());
        words.push(t.elapsed());
    }
    let mut sem = vec![];
    let mut last_sem = None;
    for _ in 0..10 {
        let t = Instant::now();
        last_sem = Some(s.search(q, &me, Some(&Concepts), 1500).unwrap());
        sem.push(t.elapsed());
    }
    words.sort();
    sem.sort();
    let (w, m) = (words[10], sem[5]);
    eprintln!(
        "corpus-scale search: fts={}ms vector-scan={}ms (chunks={chunks})",
        w.as_millis(),
        m.as_millis()
    );
    assert!(
        ["Notes 1", "Notes 4001", "Notes 8001"]
            .contains(&last_words.unwrap().hits[0].title.as_str()),
        "the needle lost at scale"
    );
    assert!(last_sem.unwrap().semantic);
    // Generous interactive bounds, not targets: a real regression trips these long before an index is justified.
    assert!(w.as_millis() < 500, "fts search {w:?} at {chunks} chunks");
    assert!(m.as_millis() < 2000, "vector scan {m:?} at {chunks} chunks");
}
