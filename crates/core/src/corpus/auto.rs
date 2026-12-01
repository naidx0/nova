//! Keeping the corpus current without anyone running an import: sources are registered once (a kind and a path), and one
//! call, [`CorpusStore::sync_all`], pulls every source, summarizes what is new and embeds what has no vector. A timer,
//! a routine or `seqd corpus sync` can run it as often as they like; a second run with nothing new does no work.
use super::adapters::{
    connector::ConnectorSource, folder::Folder, slack::SlackExport, vtt::Transcripts,
};
use super::store::CorpusStore;
use super::summarize::Summarizer;
use super::{Adapter, Report};
use crate::connectors::{Connector, Secrets};
use crate::memembed::Embedder;
use rusqlite::Result;
use serde_json::Value;
use std::path::PathBuf;

/// Documents summarized and chunks embedded by one `sync_all` at most (a first import of a large source finishes over
/// the next runs, so no single run holds the store for long).
pub const SUMMARIZE_PER_RUN: usize = 200;
pub const EMBED_PER_RUN: usize = 512;
const EMBED_BATCH: usize = 16;

/// The kinds a source can have, for usage text and errors.
pub const KINDS: &[&str] = &["folder", "transcripts", "slack_export", "connector"];

/// The adapter a stored source describes: `config` is JSON, `{"path": "/folder"}` for every file kind.
pub fn adapter_for(kind: &str, config: &str) -> Result<Box<dyn Adapter>, String> {
    let v: Value = crate::json_from_str(if config.is_empty() { "{}" } else { config })
        .map_err(|e| format!("source config is not JSON: {e}"))?;
    if kind == "connector" {
        return Err(
            "a connector source is resolved live against the app's connectors: sync with them (seqd corpus sync does)"
                .into(),
        );
    }
    let path = v["path"]
        .as_str()
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .ok_or("the source config needs a path")?;
    Ok(match kind {
        "folder" => Box::new(Folder { root: path }),
        "transcripts" => Box::new(Transcripts { root: path }),
        "slack_export" => Box::new(SlackExport { root: path }),
        other => {
            return Err(format!(
                "unknown source kind {other:?}: one of {}",
                KINDS.join(", ")
            ))
        }
    })
}

/// The adapter a stored source describes, resolving a `connector` source live against the app's connector rows and
/// the credential store (`secrets`). File kinds behave exactly as [`adapter_for`].
pub fn live_adapter(
    kind: &str,
    config: &str,
    connectors: &[Connector],
    secrets: &dyn Secrets,
) -> Result<Box<dyn Adapter>, String> {
    if kind == "connector" {
        return Ok(Box::new(ConnectorSource::for_config(
            config, connectors, secrets,
        )?));
    }
    adapter_for(kind, config)
}

/// What `sync_all` did for the whole corpus.
#[derive(Debug, Default)]
pub struct Round {
    /// Per source: its report, or why it could not run at all.
    pub sources: Vec<(String, Result<Report, String>)>,
    pub summarized: usize,
    pub embedded: usize,
}

impl CorpusStore {
    /// Every source, oldest first.
    pub fn sources(&self) -> Result<Vec<super::store::SourceRow>> {
        let mut q = self.conn.prepare(
            "SELECT id,kind,name,config,acl,cursor,last_sync,last_error FROM corpus_source ORDER BY id",
        )?;
        let rows = q.query_map([], |r| {
            Ok(super::store::SourceRow {
                id: r.get(0)?,
                kind: r.get(1)?,
                name: r.get(2)?,
                config: r.get(3)?,
                acl: r.get(4)?,
                cursor: r.get(5)?,
                last_sync: r.get(6)?,
                last_error: r.get(7)?,
            })
        })?;
        rows.collect()
    }

    /// Every access tag in use, for an owner reading their own corpus.
    pub fn all_tags(&self) -> Result<Vec<String>> {
        let mut q = self
            .conn
            .prepare("SELECT DISTINCT acl FROM corpus_doc WHERE acl<>'' ORDER BY acl")?;
        let rows = q.query_map([], |r| r.get(0))?;
        rows.collect()
    }

    /// Remove a source and everything it brought. True when it existed.
    pub fn remove_source(&mut self, name: &str) -> Result<bool> {
        let Some(src) = self.source_named(name)? else {
            return Ok(false);
        };
        self.drop_missing(src.id, &[])?;
        self.conn
            .execute("DELETE FROM corpus_source WHERE id=?1", [src.id])?;
        Ok(true)
    }

    /// Pull every source (or only `only`), then summarize and embed what is new. One source failing leaves the others.
    /// File sources only: a registered `connector` source needs [`sync_all_live`] with the app's connector rows.
    pub fn sync_all(
        &mut self,
        only: Option<&str>,
        summarizer: &dyn Summarizer,
        embedder: Option<&dyn Embedder>,
        now_ms: i64,
    ) -> Result<Round> {
        self.sync_all_live(
            only,
            summarizer,
            embedder,
            &[],
            &crate::connectors::MemSecrets::default(),
            now_ms,
        )
    }

    /// [`sync_all`] with the app's connector rows and credential store, so `connector` sources pull live. With none
    /// (or an empty list) a connector source fails by name and the rest still run.
    pub fn sync_all_live(
        &mut self,
        only: Option<&str>,
        summarizer: &dyn Summarizer,
        embedder: Option<&dyn Embedder>,
        connectors: &[Connector],
        secrets: &dyn Secrets,
        now_ms: i64,
    ) -> Result<Round> {
        let mut round = Round::default();
        for src in self.sources()? {
            if only.is_some_and(|o| o != src.name) {
                continue;
            }
            // A subscription source is pushed by its own import task, and an events feed is pulled
            // by the app's feed poll (it posts each new event to the feed's thread): no adapter pulls either here.
            if src.kind == "subscription" || src.kind == "events" {
                continue;
            }
            let result = live_adapter(&src.kind, &src.config, connectors, secrets)
                .and_then(|a| self.sync(a.as_ref(), &src.name, &src.config, &src.acl, now_ms));
            if let Err(e) = &result {
                self.finish_sync(src.id, now_ms, e)?;
            }
            round.sources.push((src.name, result));
        }
        round.summarized = self.summarize_pending(summarizer, SUMMARIZE_PER_RUN)?;
        if let Some(x) = embedder {
            while round.embedded < EMBED_PER_RUN {
                let n = self.embed_pending(x, EMBED_BATCH)?;
                if n == 0 {
                    break;
                }
                round.embedded += n;
            }
        }
        Ok(round)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::adapters::temp;
    use crate::corpus::summarize::Extractive;
    use crate::corpus::Reader;

    fn err(kind: &str, config: &str) -> String {
        adapter_for(kind, config).err().expect("refused")
    }

    fn register(s: &CorpusStore, kind: &str, name: &str, dir: &std::path::Path, acl: &str) {
        let cfg = serde_json::json!({ "path": dir }).to_string();
        s.source(kind, name, &cfg, acl).unwrap();
    }

    #[test]
    fn registered_sources_sync_summarize_and_become_searchable_in_one_call() {
        let wiki = temp("auto-wiki");
        let meets = temp("auto-meets");
        std::fs::write(
            wiki.join("refunds.md"),
            "# Refunds\nRefunds are paid within five days.",
        )
        .unwrap();
        std::fs::write(
            meets.join("m.vtt"),
            "WEBVTT\n\n00:00:01.000 --> 00:00:03.000\nAnn Lee: We decided to raise the refund window.\n",
        )
        .unwrap();
        let mut s = CorpusStore::memory().unwrap();
        register(&s, "folder", "wiki", &wiki, "");
        register(&s, "transcripts", "meetings", &meets, "team:ops");
        let r = s.sync_all(None, &Extractive, None, 5).unwrap();
        assert_eq!(r.sources.len(), 2);
        assert!(r.sources.iter().all(|(_, x)| x.is_ok()));
        assert_eq!(r.summarized, 2);
        let any = Reader::new(s.all_tags().unwrap());
        assert_eq!(
            s.search("refund window", &any, None, 800)
                .unwrap()
                .hits
                .len(),
            2
        );
        // Nobody holds the team tag: only the wiki answers.
        let f = s
            .search("refund window", &Reader::default(), None, 800)
            .unwrap();
        assert_eq!(f.hits.len(), 1);
        assert_eq!(f.hits[0].source, "wiki");
        // Nothing new: a second round does no work.
        let r2 = s.sync_all(None, &Extractive, None, 6).unwrap();
        assert_eq!((r2.summarized, r2.embedded), (0, 0));
        assert!(r2.sources.iter().all(|(_, x)| x.as_ref().unwrap().new == 0));
    }

    #[test]
    fn one_broken_source_is_reported_and_the_others_still_run() {
        let ok = temp("auto-ok");
        std::fs::write(ok.join("a.txt"), "hello world notes").unwrap();
        let mut s = CorpusStore::memory().unwrap();
        register(&s, "folder", "ok", &ok, "");
        register(
            &s,
            "slack_export",
            "gone",
            std::path::Path::new("/nonexistent/export"),
            "",
        );
        let r = s.sync_all(None, &Extractive, None, 1).unwrap();
        let by: std::collections::HashMap<_, _> =
            r.sources.iter().map(|(n, x)| (n.as_str(), x)).collect();
        assert_eq!(by["ok"].as_ref().unwrap().new, 1);
        let gone = by["gone"].as_ref().unwrap();
        assert!(!gone.error.is_empty(), "{gone:?}");
        assert!(!s
            .source_named("gone")
            .unwrap()
            .unwrap()
            .last_error
            .is_empty());
    }

    #[test]
    fn an_events_source_is_the_feed_polls_not_sync_alls() {
        // `kind: "events"` plugins register a feed the app's poll pulls (it posts each new event
        // to the feed's thread); `sync_all` leaves it alone the way it leaves a pushed import.
        let mut s = CorpusStore::memory().unwrap();
        s.source("events", "feed", r#"{"connector":"c"}"#, "")
            .unwrap();
        let r = s.sync_all(None, &Extractive, None, 1).unwrap();
        assert!(r.sources.is_empty(), "{:?}", r.sources);
        let row = s.source_named("feed").unwrap().unwrap();
        assert_eq!((row.kind.as_str(), row.last_error.as_str()), ("events", ""));
    }

    #[test]
    fn an_unknown_kind_or_a_config_without_a_path_is_refused_by_name() {
        assert!(err("zoom", r#"{"path":"/x"}"#).contains("unknown source kind"));
        assert!(err("folder", "{}").contains("path"));
        assert!(err("folder", "nope").contains("JSON"));
    }

    #[test]
    fn removing_a_source_removes_what_it_brought() {
        let d = temp("auto-rm");
        std::fs::write(d.join("a.txt"), "alpha beta").unwrap();
        let mut s = CorpusStore::memory().unwrap();
        register(&s, "folder", "f", &d, "");
        s.sync_all(None, &Extractive, None, 1).unwrap();
        assert!(s.remove_source("f").unwrap());
        assert!(!s.remove_source("f").unwrap());
        assert_eq!(s.counts().unwrap(), (0, 0, 0, 0));
        let fts: i64 = s
            .conn
            .query_row("SELECT count(*) FROM corpus_fts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fts, 0);
    }
}
