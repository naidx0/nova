//! A Pilot's Library (the second tab of its Details pane): what this Pilot made or shared, newest first. The docs it
//! wrote are the docs index's rows whose Pilot it is (`docs_list`: artifacts it published in its threads, and the notes,
//! files and apps it put on a canvas); the links it shared are the web addresses in its own replies, in its DMs, in the
//! sub-threads it worked in and under its name in a chat.
use crate::chatapi::ApiError;
use crate::docs::DocItem;
use crate::groupchat::mate_member_id;
use crate::store::Store;
use rusqlite::params;
use serde::Serialize;

/// The most docs the index is read for.
const DOCS_READ: usize = 1000;
/// The most reply rows read for links.
const LINES_READ: i64 = 4000;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LibraryItem {
    /// A doc's kind as the docs index says it (`markdown`, `html`, `csv`, `svg`, `note`, `file`, `app`), or `link`.
    pub kind: String,
    pub title: String,
    /// When it was made or last edited (ms).
    pub at: i64,
    /// The docs index's row, for a doc.
    pub doc: Option<DocItem>,
    /// The address, for a link.
    pub url: Option<String>,
    /// The thread it was written or shared in, when it was.
    pub thread_id: Option<i64>,
}

impl Store {
    /// What Pilot `pilot` (its teammate id) made or shared, newest first: its docs and the links in its replies, each
    /// link once (where it was shared last).
    pub fn pilot_library(&self, pilot: &str) -> Result<Vec<LibraryItem>, ApiError> {
        let mut out: Vec<LibraryItem> = self
            .docs_list("recent", Some(DOCS_READ))?
            .into_iter()
            .filter(|d| d.pilot.as_deref() == Some(pilot))
            .map(|d| LibraryItem {
                kind: d.kind.clone(),
                title: d.title.clone(),
                at: d.edited_at,
                thread_id: d.thread_id,
                url: None,
                doc: Some(d),
            })
            .collect();
        let lines = self.rows(
            "SELECT m.thread_id, m.body, m.created_at FROM messages m
             WHERE m.kind='text' AND m.role IN ('agent','assistant') AND (m.author=?2 OR (m.author IS NULL AND (
               EXISTS(SELECT 1 FROM app_kv k WHERE k.key='dm.thread.'||m.thread_id AND k.value=?1)
               OR (SELECT json_extract(t.body,'$.id') FROM messages t WHERE t.thread_id=m.thread_id AND t.kind='teammate'
                   ORDER BY t.id LIMIT 1)=?1)))
             ORDER BY m.id DESC LIMIT ?3",
            params![pilot, mate_member_id(pilot), LINES_READ],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)),
        )?;
        // A link to a doc already listed (its name for words, or its key as the address's last part) is that doc.
        let docs: Vec<(String, String)> = out
            .iter()
            .filter_map(|i| i.doc.as_ref())
            .map(|d| {
                (
                    d.title.trim().to_lowercase(),
                    d.id.rsplit(':').next().unwrap_or_default().to_lowercase(),
                )
            })
            .collect();
        let is_doc = |url: &str, title: &str| {
            let (title, last) = (
                title.trim().to_lowercase(),
                url.trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_lowercase(),
            );
            docs.iter()
                .any(|(name, key)| *name == title || (!key.is_empty() && *key == last))
        };
        let mut links: Vec<LibraryItem> = Vec::new();
        for (thread, body, at) in lines {
            for (url, title) in links_in(&body) {
                if is_doc(&url, &title)
                    || links.iter().any(|l| l.url.as_deref() == Some(url.as_str()))
                {
                    continue;
                }
                links.push(LibraryItem {
                    kind: "link".into(),
                    title,
                    at,
                    doc: None,
                    url: Some(url),
                    thread_id: Some(thread),
                });
            }
        }
        out.extend(links);
        crate::sort::by(&mut out, &|a, b| {
            b.at.cmp(&a.at).then(a.title.cmp(&b.title))
        });
        Ok(out)
    }
}

/// The web addresses in `text`, in order, each with its title: a Markdown link's words, else the address without its
/// scheme.
pub fn links_in(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("http") {
        let tail = &rest[at..];
        if !(tail.starts_with("https://") || tail.starts_with("http://")) {
            rest = &rest[at + 4..];
            continue;
        }
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, ')' | '>' | '<' | '"' | '`' | ']'))
            .unwrap_or(tail.len());
        let url = tail[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', '\'']);
        let host = url.split_once("://").map_or(url, |x| x.1);
        if !host.is_empty() && !out.iter().any(|(u, _)| u == url) {
            // `[words](url)`: the words before the address name it.
            let before = &rest[..at];
            let named = before
                .strip_suffix("](")
                .and_then(|b| b.rfind('[').map(|i| b[i + 1..].trim().to_string()))
                .filter(|w| !w.is_empty());
            out.push((
                url.to_string(),
                named.unwrap_or_else(|| host.trim_end_matches('/').to_string()),
            ));
        }
        rest = &tail[end..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::teammates::{marker, Teammate};
    use serde_json::json;

    fn mate(s: &Store, id: &str, name: &str) -> Teammate {
        let t: Teammate =
            serde_json::from_value(json!({"id": id, "name": name, "agent": "claude"})).unwrap();
        s.put_teammate(&t).unwrap();
        t
    }

    fn publish(s: &Store, thread: i64, key: &str, title: &str, at: i64) {
        s.conn
            .execute(
                "INSERT INTO artifacts(thread_id,key,version,title,path,kind,language,content,created_at) VALUES(?1,?2,1,?3,'','doc','markdown','words',?4)",
                params![thread, key, title, at],
            )
            .unwrap();
    }

    fn said(s: &Store, thread: i64, author: Option<&str>, body: &str, at: i64) {
        let id = s
            .add_message_by(thread, "agent", "text", body, author)
            .unwrap();
        s.conn
            .execute(
                "UPDATE messages SET created_at=?1 WHERE id=?2",
                params![at, id],
            )
            .unwrap();
    }

    #[test]
    fn a_pilots_library_is_only_what_it_made_or_shared_newest_first() {
        let s = Store::memory_db().unwrap();
        let ada = mate(&s, "ada", "Ada");
        mate(&s, "bo", "Bo");
        let dm = s.create_thread("Ada", "claude", None).unwrap();
        s.set_kv(&format!("dm.thread.{dm}"), "ada").unwrap();
        let theirs = s.create_thread("Bo", "claude", None).unwrap();
        s.set_kv(&format!("dm.thread.{theirs}"), "bo").unwrap();
        let side = s
            .create_thread_as("Open items", "claude", Some(theirs), "chat", None)
            .unwrap();
        s.add_message(side, "agent", "teammate", &marker(&ada))
            .unwrap();
        let room = s.create_thread("Launch", "claude", None).unwrap();

        publish(&s, dm, "plan", "Sprint plan", 10);
        publish(&s, side, "items", "Open items", 30);
        publish(&s, theirs, "bo-notes", "Bo's notes", 40);
        said(
            &s,
            dm,
            None,
            "See [the pricing page](https://example.com/pricing) and https://example.com/faq.",
            20,
        );
        said(
            &s,
            room,
            Some("mate:ada"),
            "Filed https://example.com/issue/7",
            50,
        );
        said(&s, theirs, None, "https://example.com/bo-only", 60);
        said(&s, room, Some("mate:bo"), "https://example.com/bo-room", 70);
        s.add_message(dm, "user", "text", "what about https://example.com/mine")
            .unwrap();

        let lib = s.pilot_library("ada").unwrap();
        let shown: Vec<(&str, &str)> = lib
            .iter()
            .map(|i| (i.kind.as_str(), i.title.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("link", "example.com/issue/7"),
                ("markdown", "Open items"),
                ("link", "example.com/faq"),
                ("link", "the pricing page"),
                ("markdown", "Sprint plan"),
            ],
            "Ada's docs and links only, newest first"
        );
        assert_eq!(lib[3].url.as_deref(), Some("https://example.com/pricing"));
        assert_eq!(lib[0].thread_id, Some(room));
        assert!(lib[1].doc.is_some() && lib[1].url.is_none());
        assert!(
            s.pilot_library("cy").unwrap().is_empty(),
            "a Pilot that made nothing has an empty library"
        );
    }

    #[test]
    fn a_link_to_a_doc_already_in_the_library_is_that_doc_once() {
        let s = Store::memory_db().unwrap();
        mate(&s, "ada", "Ada");
        let dm = s.create_thread("Ada", "claude", None).unwrap();
        s.set_kv(&format!("dm.thread.{dm}"), "ada").unwrap();
        publish(&s, dm, "sprint-plan", "Sprint plan", 10);
        said(
            &s,
            dm,
            None,
            "The plan is ready: [Sprint plan](https://example.com/plan).",
            20,
        );
        said(
            &s,
            dm,
            None,
            "Its file: https://example.com/files/sprint-plan",
            30,
        );
        said(
            &s,
            dm,
            None,
            "And [the board](https://example.com/board).",
            40,
        );
        let shown: Vec<(String, String)> = s
            .pilot_library("ada")
            .unwrap()
            .into_iter()
            .map(|i| (i.kind, i.title))
            .collect();
        assert_eq!(
            shown,
            [
                ("link".to_string(), "the board".to_string()),
                ("markdown".to_string(), "Sprint plan".to_string())
            ],
            "the doc once, by its name or its key; another link stays"
        );
    }

    #[test]
    fn links_are_read_from_markdown_and_bare_addresses_once_each() {
        let got = links_in("Read [Docs](https://a.dev/docs), then https://a.dev/docs and (https://b.dev/x). Not httpfoo.");
        assert_eq!(
            got,
            [
                ("https://a.dev/docs".to_string(), "Docs".to_string()),
                ("https://b.dev/x".to_string(), "b.dev/x".to_string()),
            ]
        );
        assert!(links_in("no address here, http alone").is_empty());
    }
}
