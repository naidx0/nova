//! The docs index of Home's Docs tab (403; GAPS `docs_list`): what Pilots and agents published in the person's chats
//! (the newest version of each artifact the harness `artifact` tool wrote; files an agent edited are code, not docs) and
//! what sits on the person's project canvases (notes, files, apps; an artifact card there is the artifact itself).
use crate::chatapi::ApiError;
use crate::factory::PERSON;
use crate::store::Store;
use rusqlite::params;
use serde::Serialize;
use std::collections::HashMap;

/// At most this many rows by default, and ever.
const LIMIT: usize = 200;
const MAX: usize = 1000;
/// How much of a doc's text is read for its preview: enough for a page's head and first words.
const PREVIEW_READ: i64 = 4000;
/// A preview's most characters: the first lines a library card has room for.
pub const PREVIEW_MAX: usize = 240;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocItem {
    /// `artifact:<thread_id>:<key>` or `canvas:<id>`.
    pub id: String,
    /// An artifact's language (`markdown`, `html`, `svg`, `csv`, `json`), or a canvas item's kind (`note`, `file`, `app`).
    pub kind: String,
    pub title: String,
    /// The thread it was written in (an artifact), else none.
    pub thread_id: Option<i64>,
    /// The title of that thread's top thread; none for a direct message or a canvas item.
    pub chat: Option<String>,
    /// The pilot whose direct message it was written in.
    pub dm: Option<String>,
    /// The project folder of its thread or canvas ("" for none).
    pub project: String,
    /// The pilot who wrote it, when a pilot did.
    pub pilot: Option<String>,
    /// Who wrote it: the pilot's name, `person`, or the agent's name.
    pub who: String,
    pub version: i64,
    pub edited_at: i64,
    /// Its first words (a page's words, never its markup), at most `PREVIEW_MAX` characters: what its card in the
    /// library shows. Empty for an app, or a doc with no words to show.
    pub preview: String,
}

impl Store {
    /// Every doc, newest edited first (`name`: by title), at most `limit` (default 200, at most 1000).
    pub fn docs_list(&self, sort: &str, limit: Option<usize>) -> Result<Vec<DocItem>, ApiError> {
        if !matches!(sort, "recent" | "name") {
            return Err(ApiError::invalid("Sort by recent or name."));
        }
        let names: HashMap<String, String> = self
            .teammates()?
            .into_iter()
            .map(|t| (t.id, t.name))
            .collect();
        let agent_name = |a: &str| {
            crate::providers::registry()
                .provider(a)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| a.to_string())
        };
        let arts = self.rows(
            "SELECT a.thread_id, a.key, a.title, a.language, a.version, a.created_at, t.agent, COALESCE(t.project,''), \
             substr(a.content, 1, ?1) \
             FROM artifacts a JOIN threads t ON t.id=a.thread_id \
             WHERE (a.path='' OR a.language IN ('html','markdown','svg','csv','json','page')) AND a.version=(SELECT MAX(version) FROM artifacts b WHERE b.thread_id=a.thread_id AND b.key=a.key)",
            [PREVIEW_READ],
            |r| {
                Ok((
                    (
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, i64>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                    ),
                    r.get::<_, String>(8)?,
                ))
            },
        )?;
        let mut out = Vec::with_capacity(arts.len());
        for ((thread, key, title, kind, version, at, agent, project), text) in arts {
            let is_page = kind == "page";
            let dm = self.dm_teammate(thread)?;
            let (mate, top) = self.asker(thread)?;
            let pilot = dm.clone().or(mate);
            let who = match &pilot {
                Some(c) => names.get(c).cloned().unwrap_or_else(|| c.clone()),
                None => agent_name(&agent),
            };
            out.push(DocItem {
                id: format!("artifact:{thread}:{key}"),
                kind,
                title,
                thread_id: Some(thread),
                chat: if dm.is_some() { None } else { top },
                dm,
                project,
                pilot,
                who,
                version,
                edited_at: at,
                preview: if is_page {
                    preview(&page_words(&text))
                } else {
                    preview(&text)
                },
            });
        }
        let canvas = self.rows(
            "SELECT id, kind, title, project, author, updated_at, substr(body, 1, ?1) FROM canvas_items WHERE hidden=0 AND kind IN ('note','file','app')",
            params![PREVIEW_READ],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, String>(6)?,
                ))
            },
        )?;
        for (id, kind, title, project, author, at, body) in canvas {
            let pilot = names.contains_key(&author).then(|| author.clone());
            let who = match (author.as_str(), &pilot) {
                ("me" | "" | PERSON, _) => PERSON.to_string(),
                (_, Some(c)) => names[c].clone(),
                (a, None) => agent_name(a),
            };
            // An app's body is its address, not words to read.
            let words = if kind == "app" {
                String::new()
            } else {
                preview(&body)
            };
            out.push(DocItem {
                id: format!("canvas:{id}"),
                kind,
                title,
                thread_id: None,
                chat: None,
                dm: None,
                project,
                pilot,
                who,
                version: 1,
                edited_at: at,
                preview: words,
            });
        }
        // Shared docs (#1677): the chat's members edit them together; the library shows the newest text.
        let chats: HashMap<String, String> = self
            .rows("SELECT id, title FROM chats", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .into_iter()
            .collect();
        for d in self.docs(None, "")? {
            out.push(DocItem {
                id: format!("shared:{}", d.uid),
                kind: d.kind,
                title: d.title,
                thread_id: None,
                chat: Some(chats.get(&d.chat).cloned().unwrap_or(d.chat)),
                dm: None,
                project: String::new(),
                pilot: None,
                who: PERSON.to_string(),
                version: 1,
                edited_at: d.updated_at,
                preview: preview(&d.text),
            });
        }
        match sort {
            "name" => crate::sort::by(&mut out, &|a, b| {
                a.title
                    .to_lowercase()
                    .cmp(&b.title.to_lowercase())
                    .then(b.edited_at.cmp(&a.edited_at))
            }),
            _ => crate::sort::by(&mut out, &|a, b| {
                b.edited_at.cmp(&a.edited_at).then(a.id.cmp(&b.id))
            }),
        }
        out.truncate(limit.unwrap_or(LIMIT).clamp(1, MAX));
        Ok(out)
    }
}

/// A Page's words (its title, then each block's `text`, in order), read straight from its JSON so a preview cut
/// short mid-document still reads: never the braces and keys.
pub fn page_words(json: &str) -> String {
    let mut out = Vec::new();
    let mut seen_title = false;
    let mut rest = json;
    while let Some(i) = rest.find('"') {
        rest = &rest[i + 1..];
        let Some(end) = rest.find('"') else { break };
        let key = &rest[..end];
        rest = &rest[end + 1..];
        let after = rest.trim_start();
        let Some(v) = after.strip_prefix(':').map(str::trim_start) else {
            continue;
        };
        let wanted = key == "text" || (key == "title" && !seen_title);
        if !wanted || !v.starts_with('"') {
            continue;
        }
        let mut s = String::new();
        let mut chars = v[1..].char_indices();
        let mut used = v.len();
        while let Some((j, c)) = chars.next() {
            match c {
                '"' => {
                    used = j + 2;
                    break;
                }
                '\\' => match chars.next().map(|x| x.1) {
                    Some('n') => s.push('\n'),
                    Some('t') => s.push(' '),
                    Some(o) => s.push(o),
                    None => break,
                },
                c => s.push(c),
            }
        }
        seen_title |= key == "title";
        out.push(s);
        rest = &v[used.min(v.len())..];
    }
    out.join("\n")
}

/// What a library card shows of a doc: its first lines, a page's words rather than its markup, markdown's heading
/// and quote marks dropped, blank lines gone, at most `PREVIEW_MAX` characters.
pub fn preview(text: &str) -> String {
    let words = if text.trim_start().starts_with('<') {
        plain_text(text)
    } else {
        text.to_string()
    };
    let lines: Vec<&str> = words
        .lines()
        .map(|l| l.trim().trim_start_matches(['#', '>']).trim())
        .filter(|l| !l.is_empty())
        .collect();
    let joined = lines.join("\n");
    match joined.char_indices().nth(PREVIEW_MAX) {
        Some((i, _)) => joined[..i].to_string(),
        None => joined,
    }
}

/// An HTML page's words: style and script blocks and every tag dropped, the common entities read, runs of space
/// folded, a block tag ending its line.
pub fn plain_text(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::new();
    let mut i = 0;
    while i < html.len() {
        if lower[i..].starts_with("<style") || lower[i..].starts_with("<script") {
            let end = if lower[i..].starts_with("<style") {
                "</style>"
            } else {
                "</script>"
            };
            i = lower[i..]
                .find(end)
                .map(|e| i + e + end.len())
                .unwrap_or(html.len());
            continue;
        }
        if html[i..].starts_with('<') {
            let close = html[i..].find('>').map(|e| i + e + 1).unwrap_or(html.len());
            let tag = &lower[i..close];
            if ["<br", "</p", "</h", "</tr", "</li", "</div", "</table"]
                .iter()
                .any(|b| tag.starts_with(b))
            {
                out.push('\n');
            } else {
                out.push(' ');
            }
            i = close;
            continue;
        }
        let ch = html[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    let out = out
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");
    out.lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use crate::store::Store;
    use crate::teammates::{marker, Teammate};
    use serde_json::json;

    fn publish(s: &Store, thread: i64, key: &str, title: &str, lang: &str, content: &str) {
        s.conn
            .execute(
                "INSERT INTO artifacts(thread_id,key,version,title,path,kind,language,content,created_at) \
                 VALUES(?1,?2,(SELECT IFNULL(MAX(version),0)+1 FROM artifacts WHERE thread_id=?1 AND key=?2),?3,'',?4,?4,?5,\
                 (SELECT IFNULL(MAX(created_at),0)+10 FROM artifacts))",
                rusqlite::params![thread, key, title, lang, content],
            )
            .unwrap();
    }

    /// The owner's docs are HTML pages: the preview shows their words, never the markup. (Moved from the Docs page
    /// with `plain_text`.)
    #[test]
    fn a_page_previews_as_its_words_even_cut_short() {
        let page = r#"{"title":"Launch report","blocks":[{"kind":"heading","data":{"text":"Where we are"}},{"kind":"stats","data":{"items":[{"k":"Signups","v":"1"}]}},{"kind":"text","data":{"text":"The **form** \"ships\"\nFriday"}},{"kind":"chart","data":{"title":"Weekly"}}]}"#;
        assert_eq!(
            super::page_words(page),
            "Launch report\nWhere we are\nThe **form** \"ships\"\nFriday"
        );
        // Cut mid-string, as the library's read is: the words so far, no braces or keys.
        let cut = &page[..page.find("ships").unwrap()];
        let w = super::page_words(cut);
        assert!(
            w.starts_with("Launch report\nWhere we are\nThe **form**"),
            "{w}"
        );
        assert!(!w.contains('{') && !w.contains("kind"), "{w}");
    }

    #[test]
    fn an_html_doc_previews_as_its_words() {
        let page = "<!doctype html><html><head><style>body{font:15px}</style></head><body><h1>Mission Control snapshot</h1><p>Ticket 152: gate &amp; tests.</p><table><tr><td>9</td><td>review</td></tr></table></body></html>";
        assert_eq!(
            super::plain_text(page),
            "Mission Control snapshot\nTicket 152: gate & tests.\n9 review"
        );
    }

    /// A card's preview is the doc's first lines as words: heading marks and blank lines go, a page reads as its
    /// words, a page cut off inside its style block shows nothing rather than CSS, and a long doc stops at the cap.
    #[test]
    fn a_preview_is_the_first_words_of_a_doc() {
        use super::{preview, PREVIEW_MAX};
        assert_eq!(
            preview("# Launch\n\n> Ship on Friday.\n- DNS switch"),
            "Launch\nShip on Friday.\n- DNS switch"
        );
        assert_eq!(
            preview("<html><body><h1>Status</h1><p>All green</p></body></html>"),
            "Status\nAll green"
        );
        assert_eq!(preview("<html><head><style>body{color:red}"), "");
        assert_eq!(preview("a,b\n1,2"), "a,b\n1,2");
        let long = "word ".repeat(200);
        assert_eq!(preview(&long).chars().count(), PREVIEW_MAX);
        assert_eq!(
            preview("Café ".repeat(100).as_str()).chars().count(),
            PREVIEW_MAX,
            "cut on a character"
        );
    }

    #[test]
    fn a_published_html_file_is_in_the_docs_index() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Pages", "claude", None).unwrap();
        s.conn
            .execute(
                "INSERT INTO artifacts(thread_id,key,version,title,path,kind,language,content,created_at) VALUES(?1,'report.html',1,'Report','report.html','artifact','html','<h1>Report</h1><p>Ready</p>',5)",
                [t],
            )
            .unwrap();
        let docs = s.docs_list("recent", None).unwrap();
        let doc = docs
            .iter()
            .find(|d| d.title == "Report")
            .expect("the HTML page is a doc");
        assert_eq!(doc.kind, "html");
        assert_eq!(
            doc.preview,
            "Report
Ready"
        );
    }

    #[test]
    fn a_shared_doc_is_in_the_library_under_its_chat() {
        let s = Store::memory_db().unwrap();
        s.conn
            .execute(
                "INSERT INTO chats(id,title,created_at) VALUES('c1','Launch',1)",
                [],
            )
            .unwrap();
        s.doc_put(&crate::store::SharedDoc {
            uid: "d1".into(),
            chat: "c1".into(),
            title: "Pricing".into(),
            kind: "markdown".into(),
            state: vec![1],
            text: "Free tier".into(),
            updated_at: 5,
        })
        .unwrap();
        let d = s.docs_list("recent", None).unwrap();
        let d = d
            .iter()
            .find(|d| d.id == "shared:d1")
            .expect("the shared doc is listed");
        assert_eq!(
            (d.title.as_str(), d.chat.as_deref(), d.edited_at),
            ("Pricing", Some("Launch"), 5)
        );
        assert_eq!(d.preview, "Free tier", "the shared doc's newest text");
    }

    #[test]
    fn docs_are_the_newest_published_artifacts_and_the_canvas_notes_files_and_apps() {
        let s = Store::memory_db().unwrap();
        let ada: Teammate =
            serde_json::from_value(json!({ "id": "ada", "name": "Ada", "agent": "claude" }))
                .unwrap();
        s.put_teammate(&ada).unwrap();
        let launch = s
            .create_thread_as("site-launch", "claude", None, "chat", Some("site"))
            .unwrap();
        let side = s
            .create_thread_as("Brief", "claude", Some(launch), "chat", Some("site"))
            .unwrap();
        s.add_message(side, "agent", "teammate", &marker(&ada))
            .unwrap();
        publish(&s, side, "launch-brief", "Launch brief", "markdown", "v1");
        publish(&s, side, "launch-brief", "Launch brief", "markdown", "v2");
        let solo = s.create_thread("Numbers", "codex", None).unwrap();
        publish(&s, solo, "checklist", "Checklist", "csv", "a,b");
        // A file the agent edited is code, not a doc.
        s.conn
            .execute(
                "INSERT INTO artifacts(thread_id,key,version,title,path,kind,language,content,created_at) VALUES(?1,'src/a.rs',1,'a','src/a.rs','code','rust','fn a(){}',5)",
                [solo],
            )
            .unwrap();
        let dm = s.create_thread("Ada", "claude", None).unwrap();
        s.set_kv(&format!("dm.thread.{dm}"), "ada").unwrap();
        publish(&s, dm, "speed", "Page speed checker", "html", "<p>");
        s.canvas_add("site", "note", "Roadmap", "Q4", "", "me")
            .unwrap();
        s.canvas_add("site", "app", "Preview", "http://localhost:3000", "", "ada")
            .unwrap();
        s.canvas_add(
            "site",
            "image",
            "Hero",
            "data:image/png;base64,AAAA",
            "",
            "me",
        )
        .unwrap();
        // The brief placed on the canvas is the brief itself, listed once.
        s.canvas_add(
            "site",
            "artifact",
            "",
            &format!("{side}:launch-brief"),
            "",
            "ada",
        )
        .unwrap();
        s.conn.execute_batch("UPDATE canvas_items SET updated_at=9000 WHERE title='Preview'; UPDATE canvas_items SET updated_at=8000 WHERE title='Roadmap';").unwrap();

        let docs = s.docs_list("recent", None).unwrap();
        type Row<'a> = (
            &'a str,
            &'a str,
            Option<&'a str>,
            Option<&'a str>,
            &'a str,
            i64,
        );
        let rows: Vec<Row> = docs
            .iter()
            .map(|d| {
                (
                    d.title.as_str(),
                    d.kind.as_str(),
                    d.chat.as_deref(),
                    d.dm.as_deref(),
                    d.who.as_str(),
                    d.version,
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("Preview", "app", None, None, "Ada", 1),
                ("Roadmap", "note", None, None, "person", 1),
                ("Page speed checker", "html", None, Some("ada"), "Ada", 1),
                ("Checklist", "csv", Some("Numbers"), None, "Codex", 1),
                ("Launch brief", "markdown", Some("site-launch"), None, "Ada", 2),
            ],
            "newest first; one row per artifact at its newest version; a side thread names its top thread; no image, no code"
        );
        assert_eq!(
            (
                docs[1].project.as_str(),
                docs[1].thread_id,
                docs[1].id.starts_with("canvas:")
            ),
            ("site", None, true)
        );
        let brief = docs.iter().find(|d| d.title == "Launch brief").unwrap();
        assert_eq!(
            (
                brief.pilot.as_deref(),
                brief.thread_id,
                brief.project.as_str()
            ),
            (Some("ada"), Some(side), "site")
        );
        assert_eq!(brief.id, format!("artifact:{side}:launch-brief"));
        let previews: Vec<(&str, &str)> = docs
            .iter()
            .map(|d| (d.title.as_str(), d.preview.as_str()))
            .collect();
        assert_eq!(
            previews,
            [
                ("Preview", ""),
                ("Roadmap", "Q4"),
                ("Page speed checker", ""),
                ("Checklist", "a,b"),
                ("Launch brief", "v2"),
            ],
            "each doc's newest words; an app's address and an empty page show none"
        );
        let by_name: Vec<String> = s
            .docs_list("name", Some(2))
            .unwrap()
            .into_iter()
            .map(|d| d.title)
            .collect();
        assert_eq!(by_name, ["Checklist", "Launch brief"]);
        assert_eq!(s.docs_list("size", None).unwrap_err().code, "invalid");
        assert!(Store::memory_db()
            .unwrap()
            .docs_list("recent", None)
            .unwrap()
            .is_empty());
    }
}
