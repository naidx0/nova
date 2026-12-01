//! Running an [`Adapter`] into the store: pull pages from the stored cursor, redact, store, keep the cursor.
use super::store::{CorpusStore, Put};
use super::{Adapter, Document};

/// Pages one sync reads at most (a source that never says it is done must still end).
const PAGES_MAX: usize = 1000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub new: usize,
    pub changed: usize,
    pub same: usize,
    pub pages: usize,
    /// Documents the source no longer holds, removed when the pull ran to its end.
    pub dropped: usize,
    pub error: String,
}

impl CorpusStore {
    /// Sync `adapter` as the source `name` (made when new; `acl` is the tag of its documents that name none).
    /// A failed pull keeps what earlier pages stored and the cursor they reached, records the error on the source and
    /// returns it in the report: the next sync resumes there.
    pub fn sync(
        &mut self,
        adapter: &dyn Adapter,
        name: &str,
        config: &str,
        acl: &str,
        now_ms: i64,
    ) -> Result<Report, String> {
        let src = self
            .source(adapter.kind(), name, config, acl)
            .map_err(|e| e.to_string())?;
        // A pull from the start reports what the whole source holds; one resumed from a cursor only reports a delta,
        // where an absent document is an imported one, not a deleted one.
        let fresh = src.cursor.is_empty();
        let mut cursor = src.cursor.clone();
        let mut report = Report::default();
        let mut done = false;
        let mut seen: Vec<String> = vec![];
        for _ in 0..PAGES_MAX {
            let page = match adapter.pull(&cursor) {
                Ok(p) => p,
                Err(e) => {
                    report.error = e;
                    break;
                }
            };
            report.pages += 1;
            for doc in &page.docs {
                seen.push(doc.ext_id.clone());
                let doc = Document {
                    ext_id: doc.ext_id.clone(),
                    title: crate::proof::redact_secrets(&doc.title),
                    author: doc.author.clone(),
                    ts: doc.ts,
                    url: doc.url.clone(),
                    acl: doc.acl.clone(),
                    text: crate::proof::redact_secrets(&doc.text),
                };
                match self.put_doc(&src, &doc).map_err(|e| e.to_string())? {
                    Put::New => report.new += 1,
                    Put::Changed => report.changed += 1,
                    Put::Same => report.same += 1,
                }
            }
            cursor = page.cursor;
            self.set_cursor(src.id, &cursor)
                .map_err(|e| e.to_string())?;
            if !page.more {
                done = true;
                break;
            }
        }
        // A full pull that ran to its end says what the source holds: what it no longer returns is gone. A failed or
        // resumed pull says nothing, and keeps everything it could not reach.
        if done && fresh && report.error.is_empty() {
            report.dropped = self
                .drop_missing(src.id, &seen)
                .map_err(|e| e.to_string())?;
        }
        self.finish_sync(src.id, now_ms, &report.error)
            .map_err(|e| e.to_string())?;
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::Pull;
    use std::cell::RefCell;

    fn doc(id: &str, text: &str) -> Document {
        Document {
            ext_id: id.into(),
            title: format!("title {id}"),
            author: "ann".into(),
            ts: 1,
            url: String::new(),
            acl: String::new(),
            text: text.into(),
        }
    }

    /// Two pages: the cursor is the page number. `fail_on` makes that page an error once.
    struct Fake {
        fail_on: RefCell<Option<String>>,
        key: &'static str,
    }
    impl Adapter for Fake {
        fn kind(&self) -> &'static str {
            "fake"
        }
        fn pull(&self, cursor: &str) -> Result<Pull, String> {
            if self.fail_on.borrow().as_deref() == Some(cursor) {
                self.fail_on.replace(None);
                return Err("source down".into());
            }
            Ok(match cursor {
                "" => Pull {
                    docs: vec![
                        doc("a", "alpha text"),
                        doc("b", &format!("beta {}", self.key)),
                    ],
                    cursor: "2".into(),
                    more: true,
                },
                _ => Pull {
                    docs: vec![doc("c", "gamma text")],
                    cursor: "3".into(),
                    more: false,
                },
            })
        }
    }

    #[test]
    fn a_second_sync_of_the_same_source_changes_nothing() {
        let mut s = CorpusStore::memory().unwrap();
        let a = Fake {
            fail_on: RefCell::new(None),
            key: "k",
        };
        let r1 = s.sync(&a, "fake1", "", "", 10).unwrap();
        assert_eq!((r1.new, r1.same, r1.pages), (3, 0, 2));
        let before = s.counts().unwrap();
        // The stored cursor is "3": a source that returns its page for it again must still be a no-op by hash.
        let r2 = s.sync(&a, "fake1", "", "", 20).unwrap();
        assert_eq!(r2.new + r2.changed, 0);
        assert_eq!(s.counts().unwrap(), before);
    }

    #[test]
    fn an_edited_document_replaces_its_chunks_and_nothing_else() {
        let mut s = CorpusStore::memory().unwrap();
        s.sync(
            &Fake {
                fail_on: RefCell::new(None),
                key: "one",
            },
            "f",
            "",
            "",
            1,
        )
        .unwrap();
        s.set_cursor(s.source_named("f").unwrap().unwrap().id, "")
            .unwrap();
        let r = s
            .sync(
                &Fake {
                    fail_on: RefCell::new(None),
                    key: "two",
                },
                "f",
                "",
                "",
                2,
            )
            .unwrap();
        assert_eq!((r.new, r.changed, r.same), (0, 1, 2));
        let n: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM corpus_fts WHERE corpus_fts MATCH 'one'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0, "the old text is gone from the index");
        assert_eq!(s.counts().unwrap().2, 3);
    }

    #[test]
    fn a_failed_page_keeps_the_first_and_resumes_there() {
        let mut s = CorpusStore::memory().unwrap();
        let a = Fake {
            fail_on: RefCell::new(Some("2".into())),
            key: "k",
        };
        let r = s.sync(&a, "f", "", "", 1).unwrap();
        assert_eq!(r.error, "source down");
        assert_eq!(r.new, 2);
        let src = s.source_named("f").unwrap().unwrap();
        assert_eq!(
            (src.cursor.as_str(), src.last_error.as_str()),
            ("2", "source down")
        );
        let r = s.sync(&a, "f", "", "", 2).unwrap();
        assert_eq!((r.new, r.error.as_str()), (1, ""));
        assert_eq!(s.source_named("f").unwrap().unwrap().last_error, "");
    }

    #[test]
    fn secrets_are_redacted_before_they_are_stored() {
        struct One;
        impl Adapter for One {
            fn kind(&self) -> &'static str {
                "one"
            }
            fn pull(&self, _: &str) -> Result<Pull, String> {
                Ok(Pull {
                    docs: vec![doc(
                        "s",
                        "deploy key sk-ant-api03-ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789abcd done",
                    )],
                    cursor: String::new(),
                    more: false,
                })
            }
        }
        let mut s = CorpusStore::memory().unwrap();
        s.sync(&One, "o", "", "", 1).unwrap();
        let t: String = s
            .conn
            .query_row("SELECT text FROM corpus_chunk", [], |r| r.get(0))
            .unwrap();
        assert!(!t.contains("ABCDEFGHIJKLMNOP"), "{t}");
        assert!(t.contains("deploy key"));
    }

    #[test]
    fn a_source_tag_applies_to_documents_that_name_none() {
        let mut s = CorpusStore::memory().unwrap();
        s.sync(
            &Fake {
                fail_on: RefCell::new(None),
                key: "k",
            },
            "f",
            "",
            "team:eng",
            1,
        )
        .unwrap();
        let n: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM corpus_doc WHERE acl='team:eng'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 3);
    }
}
