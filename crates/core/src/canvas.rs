//! The Canvas (docs/canvas-plan.md): one surface per project where the person and the agents place what the work produces.
//! An item is a note, a file (a path), an image (a fitted copy and a thumbnail), an app (a loopback URL) or an artifact (a
//! reference to a thread's artifact key; the card shows its newest version). The project is the folder path of the
//! project's threads (`threads.project`); chats with no folder share the empty key.
//!
//! Agents' artifacts land on the canvas by themselves: listing a project's canvas first adds a row for every artifact key
//! of that project's threads that has no row yet, at the end. Removing an artifact from the canvas hides its row (the
//! artifact stays in its chat, and the next listing does not add it back); removing any other item deletes it.
use crate::store::{now, project_key, project_key_sql, Result, Store};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

/// What an item can be. A survey card is slice 4.
pub const KINDS: [&str; 5] = ["note", "file", "image", "app", "artifact"];
pub const MAX_NOTE_BYTES: usize = 16 * 1024;
/// An image's fitted copy, as a data URL.
pub const MAX_IMAGE_BYTES: usize = 2 * 1024 * 1024;
/// An image's thumbnail, or the text a file keeps for its card and the pane.
pub const MAX_THUMB_BYTES: usize = 96 * 1024;
pub const MAX_TITLE_BYTES: usize = 1024;
/// A file path, an app URL or an artifact reference.
pub const MAX_REF_BYTES: usize = 4 * 1024;

/// The newest version of the artifact an `artifact` item points at.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasArtifact {
    pub id: i64,
    pub thread_id: i64,
    pub key: String,
    pub version: i64,
    pub title: String,
    pub kind: String,
    pub language: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasItem {
    pub id: i64,
    pub project: String,
    pub kind: String,
    pub title: String,
    /// Note text, file path, app URL, `<thread_id>:<key>` of an artifact, or an image's data URL. A listing leaves an
    /// image's body empty (its thumbnail is enough for a card); `canvas_item` returns it.
    pub body: String,
    /// An image's thumbnail (a data URL), or the first part of a text file.
    pub preview: String,
    pub position: i64,
    /// "me" for the person, the agent's id for an agent (slice 2).
    pub author: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub artifact: Option<CanvasArtifact>,
}

fn bad(msg: impl Into<String>) -> rusqlite::Error {
    rusqlite::Error::InvalidParameterName(msg.into())
}

const COLS: &str = "id,project,kind,title,body,preview,position,author,created_at,updated_at";
/// The same columns with an image's body left out (a listing).
const LEAN: &str =
    "id,project,kind,title,CASE WHEN kind='image' THEN '' ELSE body END,preview,position,author,created_at,updated_at";

fn row(r: &rusqlite::Row<'_>) -> Result<CanvasItem> {
    Ok(CanvasItem {
        id: r.get(0)?,
        project: r.get(1)?,
        kind: r.get(2)?,
        title: r.get(3)?,
        body: r.get(4)?,
        preview: r.get(5)?,
        position: r.get(6)?,
        author: r.get(7)?,
        created_at: r.get(8)?,
        updated_at: r.get(9)?,
        artifact: None,
    })
}

/// `<thread_id>:<key>`, the reference an `artifact` item keeps.
fn artifact_ref(body: &str) -> Option<(i64, &str)> {
    let (t, k) = body.split_once(':')?;
    let thread = t.parse().ok()?;
    (!k.is_empty()).then_some((thread, k))
}

/// http on this machine only (the app preview's guard, `app/ui/src/preview.ts`, is the stricter check before a frame).
fn loopback_http(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let name = host
        .rsplit_once(':')
        .filter(|(h, p)| !h.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        .map_or(host, |(h, _)| h);
    !host.contains('@')
        && ["localhost", "127.0.0.1", "[::1]"].contains(&name.to_ascii_lowercase().as_str())
}

/// A picture the card can draw as it is: a raster data URL (an SVG one could carry script into a frame later).
fn is_image(data: &str) -> bool {
    data.starts_with("data:image/") && !data.starts_with("data:image/svg")
}

impl Store {
    /// The newest version of the artifact `body` points at; None when it is gone.
    fn canvas_artifact(&self, body: &str) -> Result<Option<CanvasArtifact>> {
        let Some((thread, key)) = artifact_ref(body) else {
            return Ok(None);
        };
        self.conn
            .query_row(
                "SELECT id,thread_id,key,version,title,kind,language FROM artifacts WHERE thread_id=?1 AND key=?2 ORDER BY version DESC LIMIT 1",
                params![thread, key],
                |r| {
                    Ok(CanvasArtifact {
                        id: r.get(0)?,
                        thread_id: r.get(1)?,
                        key: r.get(2)?,
                        version: r.get(3)?,
                        title: r.get(4)?,
                        kind: r.get(5)?,
                        language: r.get(6)?,
                    })
                },
            )
            .optional()
    }

    fn canvas_next_position(&self, key: &str) -> Result<i64> {
        self.conn.query_row(
            "SELECT IFNULL(MAX(position),-1)+1 FROM canvas_items WHERE project=?1",
            [key],
            |r| r.get(0),
        )
    }

    /// An artifact item with its newest version (its title is the artifact's); None when the artifact is gone.
    fn canvas_resolve(&self, mut it: CanvasItem) -> Result<Option<CanvasItem>> {
        if it.kind != "artifact" {
            return Ok(Some(it));
        }
        Ok(self.canvas_artifact(&it.body)?.map(|a| {
            it.title = a.title.clone();
            it.artifact = Some(a);
            it
        }))
    }

    /// The project's canvas in its order, after placing every artifact of the project's threads that has no row yet.
    pub fn canvas_list(&self, project: &str) -> Result<Vec<CanvasItem>> {
        let key = project_key(project);
        let tx = self.conn.unchecked_transaction()?;
        let next = self.canvas_next_position(&key)?;
        // Each artifact key of the project's threads once, in the order it was first published, after the last item, in
        // the name of the thread's agent. A row that exists (shown or hidden) keeps the key off: a removed artifact does
        // not come back.
        self.conn.execute(
            &format!(
                "INSERT INTO canvas_items(project,kind,title,body,preview,position,author,created_at,updated_at)
                 SELECT ?1,'artifact','',a.thread_id||':'||a.key,'',?2+ROW_NUMBER() OVER (ORDER BY MIN(a.id))-1,MIN(t.agent),?3,?3
                 FROM artifacts a JOIN threads t ON t.id=a.thread_id
                 WHERE {}=?1 AND NOT EXISTS(SELECT 1 FROM canvas_items c WHERE c.project=?1 AND c.kind='artifact' AND c.body=a.thread_id||':'||a.key)
                 GROUP BY a.thread_id,a.key",
                project_key_sql("IFNULL(t.project,'')")
            ),
            params![key, next, now()],
        )?;
        let rows: Vec<CanvasItem> = self
            .conn
            .prepare(&format!(
                "SELECT {LEAN} FROM canvas_items WHERE project=?1 AND hidden=0 ORDER BY position,id"
            ))?
            .query_map([&key], row)?
            .collect::<Result<_>>()?;
        let mut out = Vec::with_capacity(rows.len());
        for it in rows {
            out.extend(self.canvas_resolve(it)?);
        }
        tx.commit()?;
        Ok(out)
    }

    /// One item with its whole body (an image's fitted copy).
    pub fn canvas_item(&self, id: i64) -> Result<Option<CanvasItem>> {
        let it = self
            .conn
            .query_row(
                &format!("SELECT {COLS} FROM canvas_items WHERE id=?1 AND hidden=0"),
                [id],
                row,
            )
            .optional()?;
        match it {
            Some(it) => self.canvas_resolve(it),
            None => Ok(None),
        }
    }

    /// Place a new item at the end of the project's canvas. An artifact already placed is shown again where it was.
    pub fn canvas_add(
        &self,
        project: &str,
        kind: &str,
        title: &str,
        body: &str,
        preview: &str,
        author: &str,
    ) -> Result<CanvasItem> {
        let key = project_key(project);
        if !KINDS.contains(&kind) {
            return Err(bad(format!(
                "{kind} is not a canvas item (use {})",
                KINDS.join(", ")
            )));
        }
        if title.len() > MAX_TITLE_BYTES
            || (kind != "artifact" && kind != "note" && title.trim().is_empty())
        {
            return Err(bad(format!(
                "a {kind} needs a title of at most {MAX_TITLE_BYTES} bytes"
            )));
        }
        let ok = match kind {
            "note" => !body.trim().is_empty() && body.len() <= MAX_NOTE_BYTES && preview.is_empty(),
            "file" => {
                !body.trim().is_empty()
                    && body.len() <= MAX_REF_BYTES
                    && preview.len() <= MAX_THUMB_BYTES
            }
            "image" => {
                is_image(body)
                    && body.len() <= MAX_IMAGE_BYTES
                    && (preview.is_empty() || is_image(preview))
                    && preview.len() <= MAX_THUMB_BYTES
            }
            "app" => body.len() <= MAX_REF_BYTES && loopback_http(body) && preview.is_empty(),
            _ => body.len() <= MAX_REF_BYTES && self.canvas_artifact(body)?.is_some(),
        };
        if !ok {
            return Err(bad(format!(
                "that {kind} cannot go on the canvas (empty, too large, or not the right form)"
            )));
        }
        let t = now();
        let tx = self.conn.unchecked_transaction()?;
        let placed: Option<i64> = if kind == "artifact" {
            self.conn
                .query_row(
                    "SELECT id FROM canvas_items WHERE project=?1 AND kind='artifact' AND body=?2",
                    params![key, body],
                    |r| r.get(0),
                )
                .optional()?
        } else {
            None
        };
        let id = match placed {
            Some(id) => {
                self.conn.execute(
                    "UPDATE canvas_items SET hidden=0,updated_at=?2 WHERE id=?1",
                    params![id, t],
                )?;
                id
            }
            None => {
                let pos = self.canvas_next_position(&key)?;
                self.conn.execute(
                    "INSERT INTO canvas_items(project,kind,title,body,preview,position,author,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?8)",
                    params![key, kind, title, body, preview, pos, author, t],
                )?;
                self.conn.last_insert_rowid()
            }
        };
        let it = self.conn.query_row(
            &format!("SELECT {LEAN} FROM canvas_items WHERE id=?1"),
            [id],
            row,
        )?;
        tx.commit()?;
        self.canvas_resolve(it)?
            .ok_or_else(|| bad("that artifact is gone"))
    }

    /// Take an item off its canvas: an artifact's row is hidden, any other item is deleted. False when there is none.
    pub fn canvas_remove(&self, id: i64) -> Result<bool> {
        let hidden = self.conn.execute(
            "UPDATE canvas_items SET hidden=1,updated_at=?2 WHERE id=?1 AND kind='artifact' AND hidden=0",
            params![id, now()],
        )?;
        if hidden > 0 {
            return Ok(true);
        }
        Ok(self.conn.execute(
            "DELETE FROM canvas_items WHERE id=?1 AND kind<>'artifact'",
            [id],
        )? > 0)
    }

    /// The person's order: `ids` first, in that order, then the project's other items in the order they had. An id that
    /// is not on this canvas, or a repeat, is passed over.
    pub fn canvas_reorder(&self, project: &str, ids: &[i64]) -> Result<()> {
        let key = project_key(project);
        let tx = self.conn.unchecked_transaction()?;
        let shown: Vec<i64> = self
            .conn
            .prepare(
                "SELECT id FROM canvas_items WHERE project=?1 AND hidden=0 ORDER BY position,id",
            )?
            .query_map([&key], |r| r.get(0))?
            .collect::<Result<_>>()?;
        let mut order: Vec<i64> = Vec::with_capacity(shown.len());
        for id in ids.iter().chain(shown.iter()) {
            if shown.contains(id) && !order.contains(id) {
                order.push(*id);
            }
        }
        let t = now();
        for (i, id) in order.iter().enumerate() {
            self.conn.execute(
                "UPDATE canvas_items SET position=?2,updated_at=?3 WHERE id=?1 AND position<>?2",
                params![id, i as i64, t],
            )?;
        }
        tx.commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(items: &[CanvasItem]) -> Vec<i64> {
        items.iter().map(|i| i.id).collect()
    }

    #[test]
    fn items_keep_their_order_and_the_body_of_an_image_comes_with_the_item() {
        let s = Store::memory_db().unwrap();
        let note = s
            .canvas_add("/work/demo", "note", "Launch", "Ship on Friday", "", "me")
            .unwrap();
        let file = s
            .canvas_add(
                "/work/demo",
                "file",
                "README.md",
                "/work/demo/README.md",
                "",
                "me",
            )
            .unwrap();
        let img = s
            .canvas_add(
                "/work/demo",
                "image",
                "shot.png",
                "data:image/png;base64,AAAA",
                "data:image/png;base64,AA",
                "me",
            )
            .unwrap();
        s.canvas_add("/work/other", "note", "Elsewhere", "Not here", "", "me")
            .unwrap();
        let list = s.canvas_list("/work/demo").unwrap();
        assert_eq!(ids(&list), vec![note.id, file.id, img.id]);
        assert_eq!(list[0].body, "Ship on Friday");
        assert_eq!(list[2].body, "", "a listing leaves an image's body out");
        assert_eq!(list[2].preview, "data:image/png;base64,AA");
        assert_eq!(
            s.canvas_item(img.id).unwrap().unwrap().body,
            "data:image/png;base64,AAAA"
        );
        assert_eq!(s.canvas_list("/work/other").unwrap().len(), 1);
    }

    #[test]
    fn reorder_puts_the_given_ids_first_and_keeps_the_rest_in_their_order() {
        let s = Store::memory_db().unwrap();
        let a = s.canvas_add("p", "note", "A", "a", "", "me").unwrap().id;
        let b = s.canvas_add("p", "note", "B", "b", "", "me").unwrap().id;
        let c = s.canvas_add("p", "note", "C", "c", "", "me").unwrap().id;
        let d = s.canvas_add("p", "note", "D", "d", "", "me").unwrap().id;
        let other = s.canvas_add("q", "note", "Q", "q", "", "me").unwrap().id;
        s.canvas_reorder("p", &[c, a]).unwrap();
        assert_eq!(ids(&s.canvas_list("p").unwrap()), vec![c, a, b, d]);
        // An id of another project, an unknown id and a repeat change nothing of this project's order or of the other.
        s.canvas_reorder("p", &[d, other, 999, d]).unwrap();
        assert_eq!(ids(&s.canvas_list("p").unwrap()), vec![d, c, a, b]);
        assert_eq!(ids(&s.canvas_list("q").unwrap()), vec![other]);
        // A new item goes after the last one.
        let e = s.canvas_add("p", "note", "E", "e", "", "me").unwrap().id;
        assert_eq!(ids(&s.canvas_list("p").unwrap()), vec![d, c, a, b, e]);
    }

    #[test]
    fn a_projects_artifacts_land_on_its_canvas_once_and_show_their_newest_version() {
        let s = Store::memory_db().unwrap();
        let t = s
            .create_thread_as("chat", "claude", None, "chat", Some("/work/demo"))
            .unwrap();
        let elsewhere = s
            .create_thread_as("chat", "codex", None, "chat", Some("/work/other"))
            .unwrap();
        let none = s.create_thread("loose", "claude", None).unwrap();
        let note = s
            .canvas_add("/work/demo", "note", "Plan", "first", "", "me")
            .unwrap()
            .id;
        s.add_artifact(t, "landing", "Landing", "", "html", "html", "<h1>v1</h1>")
            .unwrap();
        s.add_artifact(
            t,
            "landing",
            "Landing page",
            "",
            "html",
            "html",
            "<h1>v2</h1>",
        )
        .unwrap();
        s.add_artifact(t, "notes", "Notes", "", "markdown", "markdown", "# n")
            .unwrap();
        s.add_artifact(elsewhere, "other", "Other", "", "html", "html", "<p>x</p>")
            .unwrap();
        s.add_artifact(none, "loose", "Loose", "", "html", "html", "<p>y</p>")
            .unwrap();
        // The same folder written another way (a trailing slash, back slashes) is the same project.
        let slashed = s
            .create_thread_as("chat", "codex", None, "chat", Some(r"\work\demo\"))
            .unwrap();
        s.add_artifact(slashed, "chart", "Chart", "", "svg", "svg", "<svg/>")
            .unwrap();

        let list = s.canvas_list("/work/demo").unwrap();
        assert_eq!(
            list.len(),
            4,
            "the note, then each artifact key once: {list:?}"
        );
        assert_eq!(list[0].id, note);
        let landing = list[1]
            .artifact
            .as_ref()
            .expect("the landing card points at its artifact");
        assert_eq!(
            (
                landing.key.as_str(),
                landing.version,
                landing.title.as_str()
            ),
            ("landing", 2, "Landing page")
        );
        assert_eq!(list[1].kind, "artifact");
        assert_eq!(list[1].body, format!("{t}:landing"));
        assert_eq!(list[2].artifact.as_ref().unwrap().key, "notes");
        assert_eq!(list[3].artifact.as_ref().unwrap().key, "chart");
        assert_eq!(
            list[3].author, "codex",
            "an agent's artifact is placed in its name"
        );
        // Listing again adds nothing; a chat with no folder has the empty project's canvas.
        assert_eq!(ids(&s.canvas_list("/work/demo").unwrap()), ids(&list));
        assert_eq!(s.canvas_list("").unwrap().len(), 1);

        // Removing an artifact card hides it for good; the artifact itself stays in its chat.
        assert!(s.canvas_remove(list[1].id).unwrap());
        assert_eq!(
            ids(&s.canvas_list("/work/demo").unwrap()),
            vec![note, list[2].id, list[3].id]
        );
        assert_eq!(s.artifacts_meta_page(t, None).unwrap().items.len(), 3);
        // Removing a note deletes it; removing it again finds nothing.
        assert!(s.canvas_remove(note).unwrap());
        assert!(!s.canvas_remove(note).unwrap());
        assert_eq!(
            ids(&s.canvas_list("/work/demo").unwrap()),
            vec![list[2].id, list[3].id]
        );
    }

    #[test]
    fn an_item_that_breaks_a_rule_is_refused_and_nothing_is_written() {
        let s = Store::memory_db().unwrap();
        let big = "x".repeat(MAX_NOTE_BYTES + 1);
        for (kind, title, body, preview) in [
            ("sticker", "S", "s", ""),
            ("note", "Big", big.as_str(), ""),
            ("note", "", "", ""),
            ("file", "f", "", ""),
            ("image", "i", "https://example.com/a.png", ""),
            (
                "image",
                "i",
                "data:image/png;base64,AA",
                "data:text/html,<script>",
            ),
            ("app", "a", "https://example.com/", ""),
            ("app", "a", "http://example.com/", ""),
            ("artifact", "x", "not-a-ref", ""),
            ("artifact", "x", "999:missing", ""),
        ] {
            assert!(
                s.canvas_add("p", kind, title, body, preview, "me").is_err(),
                "{kind} {title} {}",
                &body[..body.len().min(40)]
            );
        }
        assert!(s.canvas_list("p").unwrap().is_empty());
        let app = s
            .canvas_add("p", "app", "Preview", "http://localhost:5173/", "", "me")
            .unwrap();
        assert_eq!(app.body, "http://localhost:5173/");
    }

    #[test]
    fn a_version_24_database_opens_at_25_with_the_canvas_table_and_keeps_its_rows() {
        let path = std::env::temp_dir().join(format!(
            "sequence-canvas-migrate-{}-{}.db",
            std::process::id(),
            now()
        ));
        let thread = {
            let s = Store::open(&path).unwrap();
            let t = s
                .create_thread_as("chat", "claude", None, "chat", Some("/work/demo"))
                .unwrap();
            s.add_artifact(t, "landing", "Landing", "", "html", "html", "<h1>hi</h1>")
                .unwrap();
            s.conn
                .execute_batch("DROP TABLE canvas_items; PRAGMA user_version=24;")
                .unwrap();
            t
        };
        let s = Store::open(&path).unwrap();
        let v: i64 = s
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, crate::store::SCHEMA_VERSION);
        let list = s.canvas_list("/work/demo").unwrap();
        assert_eq!(
            list.len(),
            1,
            "the artifact from before lands on the new canvas"
        );
        assert_eq!(list[0].body, format!("{thread}:landing"));
        assert_eq!(s.artifacts_meta_page(thread, None).unwrap().items.len(), 1);
        drop(s);
        let _ = std::fs::remove_file(path);
    }
}
