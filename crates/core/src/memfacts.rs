//! Memory holds facts worked out from a conversation, not copies of its lines. After a chat's turn the app asks a cheap
//! model (the one that names chats, `naming::cheap_model`) what in the new exchange will still matter later
//! ([`Store::mem_facts_ask`]); its answer becomes zero or more facts ([`Store::mem_facts_apply`]). The lines themselves
//! stay where they are, in the chat, its run log and search.
//!
//! The shape is Claude Code's auto-memory: one fact per entry, a type, a short name and one sentence that carries the
//! why when it was given; a fact is updated or forgotten, never written twice. The reconcile is mem0's (add, update,
//! forget or nothing against the facts already kept), folded into the one cheap call: the model is shown the known facts
//! by name and reuses a name to change one, and the core settles the rest by rule.
//!
//! - A fact is a layered entry ([`crate::memlayers`]): its type is the entry's `kind` ([`FactKind`]), its name the `topic`
//!   (a write on the same topic replaces the older one, kept in history), its sentence the `text`. About the person or
//!   how they want the work done: the person's own layer, read everywhere. About the work or where things are: the chat's
//!   project, else the chat.
//! - Provenance: the chat is the origin (`# title`), and the source names the line it came from, by the uid the line
//!   travels under so the fact leads to it on the person's other computers too, and the Pilot of the exchange
//!   (`fact:<message uid>:<Pilot>`; a row an older build wrote has no uid and is named by none; an older fact names
//!   the line by the id it had on the computer that wrote it, and leads to it only there).
//! - Trust: a fact the person's own line supports is trusted. One only a Pilot's line supports (it may quote a page it
//!   read) is kept unverified until the person accepts it, and is never about the person or how they want the work done;
//!   it never replaces a trusted fact, and only the person's line forgets one.
//! - Dedupe: a fact on a known name updates it; one whose words are nearly those of a kept note is nothing new.
//! - Secrets are redacted from what the model reads and from what is kept.
use crate::memlayers::{Layer, MemEntry, MemOpts, Origin, Place, Who};
use crate::store::Store;
use rusqlite::params;
use std::collections::HashSet;

/// Where a fact's source starts: `fact:<message uid>:<Pilot>`.
pub const SOURCE: &str = "fact:";
/// The newest lines one ask reads; older unread ones are left (the chat and its summary keep them).
pub const LINES_MAX: usize = 30;
/// The longest line the model reads, in bytes.
pub const LINE_MAX: usize = 1500;
/// The most known facts one ask shows the model.
pub const KNOWN_MAX: usize = 60;
/// The longest fact kept, in characters; the name's.
pub const FACT_MAX: usize = 300;
pub const NAME_MAX: usize = 60;
/// Two notes whose words overlap this much say the same thing.
const SAME_WORDS: f64 = 0.75;
/// The flag that the line copies older builds kept were forgotten.
const SAID_FORGOTTEN: &str = "mem_said_lines_forgotten";

/// What a fact is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FactKind {
    /// Who the person is: their role, what they know, what they prefer.
    User,
    /// How the person wants the Pilots to work: what to do or avoid, and why.
    Feedback,
    /// The work: decisions, constraints, goals, dates.
    Project,
    /// Where things are: links, files, documents, tools.
    Reference,
}

impl FactKind {
    pub const ALL: [FactKind; 4] = [
        FactKind::User,
        FactKind::Feedback,
        FactKind::Project,
        FactKind::Reference,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            FactKind::User => "user",
            FactKind::Feedback => "feedback",
            FactKind::Project => "project",
            FactKind::Reference => "reference",
        }
    }
    /// The kind a word names, in any case.
    pub fn parse(s: &str) -> Option<FactKind> {
        FactKind::ALL
            .into_iter()
            .find(|k| k.as_str().eq_ignore_ascii_case(s.trim()))
    }
    /// About the person: kept on their own layer, and only from their own words.
    fn personal(self) -> bool {
        matches!(self, FactKind::User | FactKind::Feedback)
    }
}

/// Whether `e` is a fact a conversation left (not a note someone typed or a Pilot wrote).
pub fn is_fact(e: &MemEntry) -> bool {
    e.source.starts_with(SOURCE) && FactKind::parse(&e.kind).is_some()
}

/// The line a fact came from (none when its source names none) and the Pilot of that exchange, from its source. A uid
/// is told by its shape first, so one made of digits is never read as an id.
pub fn provenance(source: &str) -> Option<(Option<FactLine>, Option<String>)> {
    let rest = source.strip_prefix(SOURCE)?;
    let (line, pilot) = rest.split_once(':').unwrap_or((rest, ""));
    let uid = line.len() == 32 && line.bytes().all(|b| b.is_ascii_hexdigit());
    let line = match line.parse() {
        _ if line.is_empty() => None,
        Ok(id) if !uid => Some(FactLine::Id(id)),
        _ => Some(FactLine::Uid(line.to_string())),
    };
    Some((line, Some(pilot.to_string()).filter(|p| !p.is_empty())))
}

/// How a fact's source names its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FactLine {
    /// The uid the line travels under (32 hex), the same on every computer.
    Uid(String),
    /// The id of it in the store of the computer that wrote the fact, as an older fact kept it: it leads to the line
    /// only there.
    Id(i64),
}

/// One line of the model's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// Keep this fact (new, or a change to the known one of that name).
    Keep {
        kind: FactKind,
        name: String,
        text: String,
        lines: Vec<usize>,
    },
    /// The known fact of that name is no longer true.
    Forget { name: String, lines: Vec<usize> },
}

/// The model's answer as facts: `kind | name | fact | line numbers` or `forget | name | | line numbers`, one per line.
/// Anything else (a preamble, `none`, an unknown kind, a fact with no name, no text or no line) is skipped.
pub fn parse_facts(raw: &str) -> Vec<Said> {
    let mut out = vec![];
    for l in raw.lines() {
        let l = l.trim().trim_start_matches(['-', '*', ' ']);
        let parts: Vec<&str> = l.split('|').map(str::trim).collect();
        if parts.len() != 4 {
            continue;
        }
        let name: String = one_line(parts[1]).chars().take(NAME_MAX).collect();
        let lines: Vec<usize> = parts[3]
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|n| n.parse().ok())
            .filter(|n| *n > 0)
            .collect();
        if name.is_empty() || lines.is_empty() {
            continue;
        }
        if parts[0].eq_ignore_ascii_case("forget") {
            out.push(Said::Forget { name, lines });
            continue;
        }
        let (Some(kind), text) = (FactKind::parse(parts[0]), one_line(parts[2])) else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let text = crate::recall::cut(&text, FACT_MAX);
        out.push(Said::Keep {
            kind,
            name,
            text,
            lines,
        });
    }
    out
}

/// Only bind a path present in both the fact and its cited exchange. The model supplies no hash.
fn code_evidence(repo: &str, text: &str, cited: &[&Line]) -> Option<crate::memlayers::CodeAnchor> {
    fn paths(text: &str) -> impl Iterator<Item = &str> {
        text.split(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '-' | '/' | '.'))
            .map(|s| s.trim_end_matches('.'))
    }
    paths(text)
        .filter(|p| {
            matches!(
                p.rsplit_once('.').map(|(_, ext)| ext),
                Some(
                    "rs" | "js"
                        | "mjs"
                        | "ts"
                        | "tsx"
                        | "jsx"
                        | "py"
                        | "go"
                        | "java"
                        | "kt"
                        | "swift"
                        | "c"
                        | "h"
                        | "cpp"
                        | "cs"
                        | "rb"
                        | "sh"
                        | "toml"
                        | "yaml"
                        | "yml"
                        | "md"
                )
            )
        })
        .filter(|p| cited.iter().any(|l| paths(&l.body).any(|w| w == *p)))
        .find_map(|path| crate::memlayers::CodeAnchor::capture(repo, path, None))
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One line of the exchange the model reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub id: i64,
    /// A person wrote it (not a Pilot or an agent).
    pub person: bool,
    pub who: String,
    pub body: String,
}

/// What the model is asked about one exchange, and what its answer is checked against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactsAsk {
    pub thread: i64,
    /// The last line read before this exchange, and the last line of it.
    pub from: i64,
    pub upto: i64,
    pub prompt: String,
    pub lines: Vec<Line>,
}

/// What one answer changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Learned {
    pub added: Vec<MemEntry>,
    pub updated: Vec<MemEntry>,
    pub forgotten: Vec<MemEntry>,
}

/// What the cheap model is asked: the facts already kept, by name, and the new exchange, numbered.
pub fn facts_prompt(known: &[MemEntry], lines: &[Line]) -> String {
    let mut p = String::from(
        "You keep a memory of facts from a conversation between a person and their AI assistants (Pilots), the way a \
         careful colleague remembers what matters. Read the new exchange and write down only what will still be useful \
         in a later conversation:\n\
         - user: who the person is, their role, what they know and prefer.\n\
         - feedback: how the person wants the assistants to work: what to do or avoid, and why.\n\
         - project: decisions, constraints, goals and dates of the work, including its build and CI rules. Keep the exact relative source path when given.\n\
         - reference: where things are: links, files, documents, tools.\n\
         Not a fact: greetings, what someone is about to do, a search being run, progress, anything true only for this \
         turn, and anything a known fact below already says.\n\
         Answer one fact per line, nothing else: kind | name | the fact in one sentence, with the why when it was given | \
         the numbers of the lines it comes from\n\
         The name is 2 to 5 words. To change a known fact, use its name. When the person says a known fact is no longer \
         true: forget | name | | line numbers\n\
         Nothing worth keeping: answer none.\n<known>\n",
    );
    for e in known {
        p.push_str(&format!("{} | {} | {}\n", e.kind, e.topic, e.text));
    }
    p.push_str("</known>\n<exchange>\n");
    for (i, l) in lines.iter().enumerate() {
        let role = if l.person { "person" } else { "Pilot" };
        p.push_str(&format!("{} {} ({role}): {}\n", i + 1, l.who, l.body));
    }
    p.push_str("</exchange>\n");
    p
}

pub(crate) fn facts_key(thread: i64) -> String {
    format!("memory.facts.{thread}")
}

/// The words of a note that say what it is about: lower case, three letters or more, no stop words.
fn words(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| w.chars().count() >= 3 && !crate::recall::is_stop_word(w))
        .collect()
}

fn same_words(a: &str, b: &str) -> bool {
    let (a, b) = (words(a), words(b));
    if a.is_empty() || b.is_empty() {
        return a == b;
    }
    let both = a.intersection(&b).count() as f64;
    both / a.union(&b).count() as f64 >= SAME_WORDS
}

impl Store {
    /// The exchange in `thread_id` the facts have not read yet, and what the cheap model is asked about it; `None` when
    /// there is nothing new from the person, the chat is temporary, or the thread is a bot's (a bot keeps its own
    /// memory).
    pub fn mem_facts_ask(&self, thread_id: i64) -> Result<Option<FactsAsk>, String> {
        let (who, place) = self.mem_brain_seat(thread_id);
        if !matches!(who, Who::Person(_)) {
            return Ok(None);
        }
        let chat = place.chat.unwrap_or(thread_id);
        if self.mem_is_temporary(chat)? || self.mem_is_temporary(thread_id)? {
            return Ok(None);
        }
        let from: i64 = self
            .kv(&facts_key(thread_id))
            .map_err(|e| e.to_string())?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let mut st = self
            .conn
            .prepare_cached(
                "SELECT m.id, m.role='user' AND COALESCE(cm.kind, CASE WHEN m.author IS NULL OR m.author='me' THEN 'person' END)='person',
                 COALESCE(cm.name, m.author, CASE WHEN m.role='user' THEN 'me' ELSE m.role END),
                 CASE WHEN m.role='agent' AND json_valid(m.body) THEN COALESCE(json_extract(m.body,'$.delta'),m.body) ELSE m.body END
                 FROM messages m LEFT JOIN chat_members cm ON cm.chat_id='n'||m.thread_id AND cm.id=m.author
                 WHERE m.thread_id=?1 AND m.kind='text' AND m.id>?2 ORDER BY m.id",
            )
            .map_err(|e| e.to_string())?;
        let mut lines: Vec<Line> = st
            .query_map(params![thread_id, from], |r| {
                Ok(Line {
                    id: r.get(0)?,
                    person: r.get(1)?,
                    who: r.get(2)?,
                    body: r.get(3)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<rusqlite::Result<_>>()
            .map_err(|e| e.to_string())?;
        lines.retain(|l| !l.body.trim().is_empty());
        if !lines.iter().any(|l| l.person) {
            return Ok(None);
        }
        let upto = lines.last().map_or(from, |l| l.id);
        let lines: Vec<Line> = lines
            .split_off(lines.len().saturating_sub(LINES_MAX))
            .into_iter()
            .map(|l| Line {
                body: crate::recall::cut(&crate::proof::redact(&one_line(&l.body)), LINE_MAX),
                ..l
            })
            .collect();
        let known = self.mem_facts_known(&place)?;
        let shown: Vec<MemEntry> = known
            .into_iter()
            .filter(is_fact)
            .filter(|e| !e.needs_recheck())
            .take(KNOWN_MAX)
            .collect();
        Ok(Some(FactsAsk {
            thread: thread_id,
            from,
            upto,
            prompt: facts_prompt(&shown, &lines),
            lines,
        }))
    }

    /// The live notes a fact from `place` is reconciled against, newest first: the person's own layer and the place's
    /// project and chat.
    fn mem_facts_known(&self, place: &Place) -> Result<Vec<MemEntry>, String> {
        let me = Who::Person("me".into());
        let mut out = vec![];
        for layer in [Layer::Person, Layer::Project, Layer::Chat] {
            let Ok((key, home)) = self.target(&me, place, layer) else {
                continue;
            };
            let mut st = self
                .conn
                .prepare_cached(&format!(
                    "SELECT {} FROM mem_entries WHERE owner_kind='person' AND owner_id='me' AND layer=?1 AND layer_key=?2
                     AND home IS ?3 AND deleted_at IS NULL AND superseded_by IS NULL ORDER BY updated_at DESC, id DESC",
                    crate::memlayers::COLS
                ))
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map(params![layer.as_str(), key, home], crate::memlayers::row)
                .map_err(|e| e.to_string())?;
            for r in rows {
                out.push(r.map_err(|e| e.to_string())?);
            }
        }
        crate::sort::by_key(&mut out, |e| std::cmp::Reverse((e.updated_at, e.id)));
        Ok(out)
    }

    /// The layer a fact of `kind` is kept on at `place`: the person's own for one about them, else the project, else the
    /// chat.
    fn mem_fact_layer(&self, place: &Place, kind: FactKind) -> Layer {
        let me = Who::Person("me".into());
        if kind.personal() {
            return Layer::Person;
        }
        [Layer::Project, Layer::Chat]
            .into_iter()
            .find(|l| self.target(&me, place, *l).is_ok())
            .unwrap_or(Layer::Person)
    }

    /// The model's answer to `ask`, kept as facts in `ask.thread`'s places (see the module's rules). The exchange is
    /// read once: a second answer for the same lines (two turns that asked at once) changes nothing.
    pub fn mem_facts_apply(&self, ask: &FactsAsk, raw: &str) -> Result<Learned, String> {
        let key = facts_key(ask.thread);
        let now_from: i64 = self
            .kv(&key)
            .map_err(|e| e.to_string())?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let mut out = Learned::default();
        if now_from != ask.from {
            return Ok(out);
        }
        self.set_kv(&key, &ask.upto.to_string())
            .map_err(|e| e.to_string())?;
        let (_, place) = self.mem_brain_seat(ask.thread);
        let me = Who::Person("me".into());
        let pilot = ask
            .lines
            .iter()
            .find(|l| !l.person)
            .map(|l| l.who.clone())
            .or_else(|| self.mem_pilot_of_thread(ask.thread))
            .unwrap_or_default();
        let label = self
            .thread(ask.thread)
            .ok()
            .flatten()
            .map(|t| format!("# {}", t.title))
            .unwrap_or_default();
        let mut known = self.mem_facts_known(&place)?;
        for said in parse_facts(raw) {
            let cited: Vec<&Line> = match &said {
                Said::Keep { lines, .. } | Said::Forget { lines, .. } => {
                    lines.iter().filter_map(|n| ask.lines.get(n - 1)).collect()
                }
            };
            let Some(first) = cited.iter().find(|l| l.person).or(cited.first()) else {
                continue;
            };
            let by_person = first.person;
            match said {
                Said::Forget { name, .. } => {
                    let Some(e) = known
                        .iter()
                        .find(|e| is_fact(e) && e.topic.eq_ignore_ascii_case(&name))
                        .cloned()
                    else {
                        continue;
                    };
                    if !by_person {
                        continue;
                    }
                    let gone = self.mem_forget(&me, &self.mem_place_of(&e), e.id)?;
                    known.retain(|k| k.id != e.id);
                    out.forgotten.push(gone);
                }
                Said::Keep {
                    kind, name, text, ..
                } => {
                    if kind.personal() && !by_person {
                        continue;
                    }
                    let Ok(text) = crate::memlayers::clean(&text) else {
                        continue;
                    };
                    let layer = self.mem_fact_layer(&place, kind);
                    let local = known.iter().filter(|e| e.layer == layer);
                    let named = local
                        .clone()
                        .find(|e| is_fact(e) && e.topic.eq_ignore_ascii_case(&name));
                    let near = local.clone().find(|e| same_words(&e.text, &text));
                    let old = match (named, near) {
                        (Some(e), _) => Some(e),
                        // A near-copy of a note the person typed is theirs to change: nothing new.
                        (None, Some(e)) if !is_fact(e) => continue,
                        (None, near) => near,
                    }
                    .cloned();
                    if let Some(o) = &old {
                        if words(&o.text) == words(&text) || (o.reviewed && !by_person) {
                            continue;
                        }
                    }

                    let write_place = old
                        .as_ref()
                        .map_or_else(|| place.clone(), |o| self.mem_place_of(o));
                    if self
                        .mem_may_write_in(ask.thread, layer, &write_place)
                        .is_err()
                    {
                        continue;
                    }
                    // The uid the line travels under (a piece of a reply not folded yet: its reply's). A row an older
                    // build wrote has none and is named by none: its id here is some other row's on another computer.
                    let line = match self.message_uid(first.id) {
                        Ok(Some(uid)) => uid,
                        _ => self
                            .reply_uid_of(first.id)
                            .ok()
                            .flatten()
                            .unwrap_or_default(),
                    };
                    let opts = MemOpts {
                        kind: kind.as_str().into(),
                        source: format!("{SOURCE}{line}:{pilot}"),
                        topic: old.as_ref().map_or(name, |o| o.topic.clone()),
                        origin: Origin {
                            anchor: if layer == Layer::Project {
                                place
                                    .project
                                    .as_deref()
                                    .and_then(|repo| code_evidence(repo, &text, &cited))
                            } else {
                                None
                            },
                            kind: "chat".into(),
                            reference: ask.thread.to_string(),
                            label: label.clone(),
                        },
                        unreviewed: !by_person,
                        ..Default::default()
                    };
                    let e = self.mem_remember(&me, &write_place, layer, &text, &opts)?;
                    if let Some(o) = &old {
                        known.retain(|k| k.id != o.id);
                        out.updated.push(e.clone());
                    } else {
                        out.added.push(e.clone());
                    }
                    known.insert(0, e);
                }
            }
        }
        Ok(out)
    }

    /// Forget, once per store, the copies of chat lines older builds kept as notes (`said:` sources): the lines are the
    /// chat's, still in it, its run log and search, and memory holds facts. They stay restorable for the retention
    /// period, as any forgotten note does. How many were forgotten.
    pub fn mem_forget_said_lines_once(&self) -> usize {
        if self.kv(SAID_FORGOTTEN).ok().flatten().is_some() {
            return 0;
        }
        let ids: Vec<i64> = self
            .conn
            .prepare("SELECT id FROM mem_entries WHERE source LIKE 'said:%' AND deleted_at IS NULL ORDER BY id")
            .and_then(|mut st| st.query_map([], |r| r.get(0))?.collect())
            .unwrap_or_default();
        let me = Who::Person("me".into());
        let mut n = 0;
        for id in ids {
            let Ok(Some(e)) = self.mem_entry(id) else {
                continue;
            };
            if self.mem_forget(&me, &self.mem_place_of(&e), id).is_ok() {
                n += 1;
            }
        }
        let _ = self.set_kv(SAID_FORGOTTEN, &n.to_string());
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_facts_source_names_its_line_and_pilot() {
        let uid = "0123456789abcdef0123456789abcdef";
        assert_eq!(
            provenance(&format!("fact:{uid}:Rook")),
            Some((Some(FactLine::Uid(uid.into())), Some("Rook".into())))
        );
        // A uid that happens to be all digits is too long to be an id.
        assert_eq!(
            provenance("fact:01234567890123456789012345678901:"),
            Some((
                Some(FactLine::Uid("01234567890123456789012345678901".into())),
                None
            ))
        );
        assert_eq!(
            provenance("fact:41:Rook"),
            Some((Some(FactLine::Id(41)), Some("Rook".into()))),
            "an older fact's"
        );
        // A uid all of whose 32 characters are digits, with leading zeros, is a uid by its shape, never id 41.
        assert_eq!(
            provenance("fact:00000000000000000000000000000041:"),
            Some((
                Some(FactLine::Uid("00000000000000000000000000000041".into())),
                None
            ))
        );
        // Changed with the rule that a line with no uid is named by none: such a source is now a fact's that still
        // knows its Pilot, where it used to be no provenance at all.
        assert_eq!(provenance("fact::Rook"), Some((None, Some("Rook".into()))));
        assert_eq!(provenance("run:r1"), None);
    }

    #[test]
    fn notes_with_nearly_the_same_words_say_the_same_thing() {
        assert!(same_words(
            "The person prefers short answers.",
            "Person prefers SHORT answers"
        ));
        assert!(!same_words(
            "The person prefers short answers.",
            "The person prefers long answers with examples."
        ));
    }
}
