//! The corpus's search as a seat sees it: meaning without shared words, the access floor, the token budget, the
//! per-document cap and the gloss bridge. No model runs: the embedder is a fixed concept table and the summarizer a
//! fixed gloss, so every number here is deterministic.
use sequence_core::corpus::summarize::{Summarizer, Summary};
use sequence_core::corpus::{Adapter, CorpusStore, Document, Pull, Reader};
use sequence_core::memembed::Embedder;

/// Words of one concept share a dimension, so two texts about one idea share a direction with no word in common.
struct Concepts;
const CONCEPTS: &[&[&str]] = &[
    &[
        "ship",
        "deploy",
        "deploys",
        "release",
        "live",
        "vercel",
        "production",
    ],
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
                    v.push(0.01); // never a zero vector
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

fn doc(id: &str, title: &str, acl: &str, text: &str) -> Document {
    Document {
        ext_id: id.into(),
        title: title.into(),
        author: String::new(),
        ts: 0,
        url: String::new(),
        acl: acl.into(),
        text: text.into(),
    }
}

fn store(docs: Vec<Document>) -> CorpusStore {
    let mut s = CorpusStore::memory().unwrap();
    s.sync(&Docs(docs), "src", "", "", 1).unwrap();
    while s.embed_pending(&Concepts, 16).unwrap() > 0 {}
    s
}

#[test]
fn a_paraphrase_with_no_shared_word_is_found_by_meaning_only_with_an_embedder() {
    let s = store(vec![
        doc(
            "a",
            "Release process",
            "",
            "We deploy to Vercel every Friday.",
        ),
        doc(
            "b",
            "Time off",
            "",
            "Employees get twenty days of vacation.",
        ),
    ]);
    let me = Reader::default();
    let words_only = s.search("ship the website live", &me, None, 500).unwrap();
    assert!(
        words_only.hits.is_empty(),
        "no shared word, no embedder: abstain"
    );
    let found = s
        .search("ship the website live", &me, Some(&Concepts), 500)
        .unwrap();
    assert!(found.semantic);
    assert_eq!(found.hits.len(), 1, "{found:?}");
    assert_eq!(found.hits[0].title, "Release process");
    assert_eq!(found.hits[0].why, "meaning");
}

#[test]
fn a_chunk_the_seat_may_not_read_is_never_returned_by_either_ranking() {
    let s = store(vec![
        doc(
            "a",
            "Leads",
            "slack:leads",
            "Layoffs and redundancies are planned.",
        ),
        doc("b", "Handbook", "", "Layoffs are announced by the CEO."),
    ]);
    let me = Reader::default();
    for q in ["layoffs", "cuts planned redundancies"] {
        let f = s.search(q, &me, Some(&Concepts), 800).unwrap();
        assert!(f.hits.iter().all(|h| h.title != "Leads"), "{q}: {f:?}");
    }
    let lead = Reader::new(["slack:leads"]);
    let f = s
        .search("redundancies", &lead, Some(&Concepts), 800)
        .unwrap();
    assert!(f.hits.iter().any(|h| h.title == "Leads"));
    // An unrelated tag opens nothing.
    let other = Reader::new(["slack:other"]);
    assert!(s
        .search("redundancies", &other, Some(&Concepts), 800)
        .unwrap()
        .hits
        .iter()
        .all(|h| h.title != "Leads"));
}

#[test]
fn the_budget_caps_a_hit_list_and_says_what_it_left_out() {
    let docs: Vec<Document> = (0..30)
        .map(|i| {
            doc(
                &format!("d{i}"),
                &format!("Meeting {i}"),
                "",
                &format!("pricing review {i} {}", "word ".repeat(100)),
            )
        })
        .collect();
    let s = store(docs);
    let me = Reader::default();
    let small = s.search("pricing review", &me, None, 400).unwrap();
    let big = s.search("pricing review", &me, None, 4000).unwrap();
    let cost = |f: &sequence_core::corpus::Found| -> usize {
        f.hits
            .iter()
            .map(|h| sequence_core::corpus::tokens(&h.text) + 30)
            .sum()
    };
    assert!(small.hits.len() < big.hits.len());
    assert!(cost(&small) <= 400 + 30 * 2, "{}", cost(&small));
    assert!(small.left_out > 0);
    assert!(!small.hits.is_empty(), "a tiny budget still answers");
}

#[test]
fn one_document_gives_at_most_two_chunks() {
    let long: String = (0..40)
        .map(|i| format!("budget line {i} {}\n", "filler ".repeat(40)))
        .collect();
    let s = store(vec![
        doc("a", "Budget", "", &long),
        doc("b", "Other", "", "budget note"),
    ]);
    let f = s.search("budget", &Reader::default(), None, 5000).unwrap();
    assert!(f.hits.iter().filter(|h| h.title == "Budget").count() <= 2);
    assert!(f.hits.iter().any(|h| h.title == "Other"));
    // The cap is applied to the candidates, so a document's other chunks are never ranked at all.
    assert_eq!(f.hits.len(), 3);
}

#[test]
fn a_gloss_written_after_import_bridges_vocabulary_and_shows_the_summary_once() {
    struct Fixed;
    impl Summarizer for Fixed {
        fn summarize(&self, _: &str, _: &str) -> Option<Summary> {
            Some(Summary {
                gloss: "website launch go-live".into(),
                summary: "How releases reach production.".into(),
            })
        }
    }
    let mut s = store(vec![doc(
        "a",
        "Release process",
        "",
        "We deploy to Vercel every Friday.\n\nRollbacks use the dashboard.",
    )]);
    let me = Reader::default();
    assert!(s
        .search("website launch", &me, None, 500)
        .unwrap()
        .hits
        .is_empty());
    assert_eq!(s.summarize_pending(&Fixed, 10).unwrap(), 1);
    assert_eq!(
        s.summarize_pending(&Fixed, 10).unwrap(),
        0,
        "once per document"
    );
    let f = s.search("website launch", &me, None, 500).unwrap();
    assert_eq!(f.hits.len(), 1);
    assert_eq!(f.hits[0].summary, "How releases reach production.");
}

#[test]
fn a_changed_document_is_summarized_and_embedded_again() {
    let mut s = store(vec![doc("a", "Plan", "", "first version about vacation")]);
    s.summarize_pending(&sequence_core::corpus::summarize::Extractive, 10)
        .unwrap();
    let before = s.counts().unwrap();
    s.sync(
        &Docs(vec![doc("a", "Plan", "", "second version about salary")]),
        "src",
        "",
        "",
        2,
    )
    .unwrap();
    assert_eq!(
        s.summarize_pending(&sequence_core::corpus::summarize::Extractive, 10)
            .unwrap(),
        1
    );
    while s.embed_pending(&Concepts, 16).unwrap() > 0 {}
    assert_eq!(
        s.counts().unwrap(),
        before,
        "same shape, no stale vectors or chunks left behind"
    );
    let f = s
        .search("raise", &Reader::default(), Some(&Concepts), 500)
        .unwrap();
    assert_eq!(f.hits.len(), 1);
}

#[test]
fn one_long_repetitive_document_cannot_starve_the_others_of_candidates() {
    // 200 chunks of one document all outrank a single short note on bm25; the note must still be found, by words and
    // by meaning. Before the per-document candidate cap the 50 candidates were all the long document's.
    let long: String = (0..400)
        .map(|i| format!("refund budget detail {i} {}\n", "pad ".repeat(60)))
        .collect();
    let s = store(vec![
        doc("a", "Huge log", "", &long),
        doc("b", "Policy", "", "Refund budget approved for ship week."),
    ]);
    let me = Reader::default();
    let words = s.search("refund budget", &me, None, 2000).unwrap();
    assert!(words.hits.iter().any(|h| h.title == "Policy"), "{words:?}");
    assert!(words.hits.iter().filter(|h| h.title == "Huge log").count() <= 2);
    let both = s
        .search("refund budget ship", &me, Some(&Concepts), 2000)
        .unwrap();
    assert!(both.hits.iter().any(|h| h.title == "Policy"), "{both:?}");
}
