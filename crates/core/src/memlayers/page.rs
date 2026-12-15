//! What Settings > Memory (613) draws for one person (GAPS 2.4): the notes as cards, the topic graph and the timeline.
//! A person sees their own layer, the work layers of the workspaces they are in, and the Pilots' notes; never another
//! person's own layer.
use super::*;

/// What a card says a note came from: its origin's label, else a word for its kind.
pub fn source_label(o: &Origin) -> String {
    if !o.label.is_empty() {
        return o.label.clone();
    }
    match o.kind.as_str() {
        "dm" => "DM",
        "session" => "Session",
        "import" => "Imported",
        "manual" => "Added by you",
        _ => "",
    }
    .into()
}

/// A note as the Memory page and a card draw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Note {
    #[serde(flatten)]
    pub entry: MemEntry,
    pub stale: bool,
    pub source_label: String,
    /// The Pilot that wrote it; `None` for a person's.
    pub pilot: Option<String>,
    /// Who reads it: "workspace" for a note a team workspace's members' Pilots share, "personal" for every other (the
    /// person's own layer, a Pilot's own notes, the Personal workspace, a place outside every workspace).
    pub scope: &'static str,
    /// The team workspace a "workspace" note lives in.
    pub workspace: Option<String>,
    /// Who added it, a person or a Pilot: its first history row's author, so a move keeps it.
    pub added_by: Who,
    /// What found it for the query asked (words, meaning or both); none with no query.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub found: Option<MatchKind>,
    /// Where the query's words were in a note its words found; none when they were not (or with no query).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub found_in: Option<WordsIn>,
    /// A fact a conversation left ([`crate::memfacts`]): the chat line it came from, and the Pilot of that exchange.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_turn: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_pilot: Option<String>,
}

/// The part of a note a query's words were in, the first that holds one: the text the row shows, its topic, or the
/// aliases an agent gave it (never shown).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WordsIn {
    Text,
    Topic,
    Aliases,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct NoteFilter {
    #[serde(default)]
    #[serde(alias = "captain")]
    pub pilot: Option<String>,
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Node {
    pub id: String,
    /// note, topic or pilot.
    pub kind: &'static str,
    pub label: String,
    /// A topic's distinct Pilots ("Shared by 3 pilots").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pilots: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    /// wrote (pilot to note) or about (note to topic).
    pub kind: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Moment {
    pub id: i64,
    pub uid: String,
    pub topic: String,
    /// create, edit, delete, restore, move, supersede, review or purged.
    pub op: String,
    pub text: String,
    pub by: String,
    pub at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Timeline {
    pub items: Vec<Moment>,
    /// The cursor for the next page; `None` at the end.
    pub next: Option<i64>,
}

#[derive(Debug, Default, Serialize)]
pub struct MemoryRecheck {
    pub checked: usize,
    pub stale: usize,
}

impl Store {
    /// Count visible live anchors without the page limit or loading card metadata.
    pub fn memory_recheck(&self, by: &str, project_dir: &str) -> Result<MemoryRecheck, String> {
        let key = crate::matememory::project_scope(Some(project_dir)).ok_or("Missing project")?;
        let mut query = self
            .conn
            .prepare(&format!(
                "SELECT {COLS} FROM mem_entries WHERE layer='project' AND layer_key=?1
             AND deleted_at IS NULL AND superseded_by IS NULL"
            ))
            .map_err(db)?;
        let mut counts = MemoryRecheck::default();
        for entry in query.query_map([key], row).map_err(db)? {
            let entry = entry.map_err(db)?;
            if entry.origin.anchor.is_some() && self.page_shows(by, &entry) {
                counts.checked += 1;
                counts.stale += usize::from(entry.needs_recheck());
            }
        }
        Ok(counts)
    }

    /// Whether the Memory page of person `by` shows `e`.
    pub(crate) fn page_shows(&self, by: &str, e: &MemEntry) -> bool {
        match (&e.owner, e.layer, &e.home) {
            (Who::Person(p), Layer::Person, _) => p == by,
            (_, _, Some(h)) => self.is_member(h, by).unwrap_or(false),
            // A person's note at a work layer outside every workspace (no home) is still theirs on this machine.
            (Who::Person(p), ..) => p == by,
            _ => true,
        }
    }

    /// The live notes person `by` sees, newest first, or best first for a query; narrowed to one Pilot or one topic.
    pub fn mem_notes(&self, by: &str, f: &NoteFilter) -> Result<Vec<Note>, String> {
        let mut st = self
            .conn
            .prepare(&format!(
                "SELECT {COLS} FROM mem_entries WHERE deleted_at IS NULL AND superseded_by IS NULL
                 AND (?1 IS NULL OR (owner_kind='teammate' AND owner_id=?1)) AND (?2 IS NULL OR lower(topic)=lower(?2))
                 ORDER BY updated_at DESC, id DESC"
            ))
            .map_err(db)?;
        let mut all: Vec<MemEntry> = st
            .query_map(params![f.pilot, f.topic], row)
            .map_err(db)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db)?;
        all.retain(|e| self.page_shows(by, e));
        // The same ranking a Pilot's search and a turn's recall use: words and meaning fused, the same floors.
        let mut fused = None;
        let mut text_hits = HashSet::new();
        let mut topic_hits = HashSet::new();
        if let Some(q) = f.query.as_deref().filter(|q| !q.trim().is_empty()) {
            let refs: Vec<&MemEntry> = all.iter().collect();
            let word = match crate::recall::fts_terms(q) {
                Some(t) => {
                    text_hits = self.mem_fts_in("text", &t)?;
                    topic_hits = self.mem_fts_in("topic", &t)?;
                    self.mem_ranked(&t, &refs)?
                }
                None => vec![],
            };
            let found = Fused::new(word, self.mem_semantic(self.embed_early(q), &refs)?);
            let at: HashMap<i64, usize> = found
                .order
                .iter()
                .enumerate()
                .map(|(i, id)| (*id, i))
                .collect();
            all.retain(|e| at.contains_key(&e.id));
            crate::sort::by_key(&mut all, |e| at[&e.id]);
            fused = Some(found);
        }
        all.truncate(f.limit.unwrap_or(500));
        Ok(all
            .into_iter()
            .map(|e| {
                let found = fused.as_ref().map(|x| x.kind(e.id));
                let found_in =
                    matches!(found, Some(MatchKind::Keyword | MatchKind::Both)).then(|| {
                        if text_hits.contains(&e.id) {
                            WordsIn::Text
                        } else if topic_hits.contains(&e.id) {
                            WordsIn::Topic
                        } else {
                            WordsIn::Aliases
                        }
                    });
                Note {
                    found,
                    found_in,
                    ..self.mem_note(e)
                }
            })
            .collect())
    }

    /// The ids whose column `col` (of `mem_fts`) holds a word of the full-text query `terms`.
    fn mem_fts_in(&self, col: &str, terms: &str) -> Result<HashSet<i64>, String> {
        let mut st = self
            .conn
            .prepare_cached("SELECT rowid FROM mem_fts WHERE mem_fts MATCH ?1")
            .map_err(db)?;
        let ids = st
            .query_map([format!("{col} : ({terms})")], |r| r.get(0))
            .map_err(db)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db);
        ids
    }

    /// The notes of [`Store::mem_notes`] as a graph: each note, its topic and the Pilot that wrote it.
    pub fn memory_graph(&self, by: &str, f: &NoteFilter) -> Result<Graph, String> {
        let mut g = Graph::default();
        let mut topics: Vec<(String, String, Vec<String>)> = vec![];
        for n in self.mem_notes(by, f)? {
            let e = &n.entry;
            g.nodes.push(Node {
                id: e.uid.clone(),
                kind: "note",
                label: crate::recall::cut(&e.text, 80),
                pilots: None,
            });
            if let Some(c) = &n.pilot {
                let id = format!("pilot:{c}");
                if !g.nodes.iter().any(|x| x.id == id) {
                    g.nodes.push(Node {
                        id: id.clone(),
                        kind: "pilot",
                        label: c.clone(),
                        pilots: None,
                    });
                }
                g.edges.push(Edge {
                    from: id,
                    to: e.uid.clone(),
                    kind: "wrote",
                });
            }
            if e.topic.is_empty() {
                continue;
            }
            let id = format!("topic:{}", e.topic.to_lowercase());
            g.edges.push(Edge {
                from: e.uid.clone(),
                to: id.clone(),
                kind: "about",
            });
            match topics.iter_mut().find(|t| t.0 == id) {
                Some(t) => t.2.extend(n.pilot.clone()),
                None => topics.push((id, e.topic.clone(), n.pilot.clone().into_iter().collect())),
            }
        }
        for (id, label, mut pilots) in topics {
            pilots.sort();
            pilots.dedup();
            g.nodes.push(Node {
                id,
                kind: "topic",
                label,
                pilots: Some(pilots.len()),
            });
        }
        Ok(g)
    }

    /// Every change to the notes person `by` sees, newest first, `limit` at a time; `cursor` is the `next` a page gave.
    pub fn memory_timeline(
        &self,
        by: &str,
        cursor: Option<i64>,
        limit: usize,
    ) -> Result<Timeline, String> {
        let mut st = self
            .conn
            .prepare(
                "SELECT h.id, h.entry_id, h.op, h.text, h.by, h.at FROM mem_history h
                 WHERE (?1 IS NULL OR h.id < ?1) ORDER BY h.id DESC",
            )
            .map_err(db)?;
        let rows = st
            .query_map(params![cursor], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })
            .map_err(db)?;
        let limit = limit.clamp(1, 500);
        let mut t = Timeline::default();
        for r in rows {
            let (id, entry, op, text, by_who, at): (i64, i64, String, String, String, i64) =
                r.map_err(db)?;
            if t.items.len() == limit {
                t.next = t.items.last().map(|m| m.id);
                break;
            }
            // A purged entry is gone, and with it what would say whose it was: it is left out.
            let Some(e) = self.mem_entry(entry)?.filter(|e| self.page_shows(by, e)) else {
                continue;
            };
            t.items.push(Moment {
                id,
                uid: e.uid,
                topic: e.topic,
                op,
                text,
                by: by_who,
                at,
            });
        }
        Ok(t)
    }
}
