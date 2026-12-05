//! Shared docs (#1677): a document everyone in a trusted chat edits, merged with Yrs (the Yjs CRDT) so concurrent
//! edits on different machines converge. The store keeps the merged state and its plain text
//! ([`sequence_core::store::SharedDoc`]); peers exchange state vectors and send only the diff the other side lacks.
use sequence_core::store::{SharedDoc, Store};
use serde::{Deserialize, Serialize};
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{
    Any, Assoc, Doc, GetString, IndexedSequence, Map, Out, ReadTxn, StateVector, StickyIndex, Text,
    Transact, Update,
};

const BODY: &str = "body";
/// The doc's own facts, synced with it: `kind` ("sheet" for [`crate::sheets`]; none for a text doc).
pub(crate) const META: &str = "meta";
/// The doc's comments, a map from comment id to its JSON, in the same Yrs doc as the text: they merge, sync and catch
/// up with it, and a comment's range is two sticky positions, so it moves with the text edited around it.
const COMMENTS: &str = "comments";
/// The longest comment, in characters.
pub const COMMENT_MAX: usize = 4000;

/// A place on a page of a read-only doc (a deck's PDF): `x` and `y` from the page's top left, 0 to 1 of its size.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub page: u32,
    pub x: f32,
    pub y: f32,
}

/// What a comment is on: characters of the text, or a spot on a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Anchor {
    Range(u32, u32),
    Spot(Spot),
}

/// One comment on a shared doc as it reads now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub id: String,
    /// The name of the person who wrote it, as their machine gave it (the chat is trusted, as for edits).
    pub by: String,
    pub text: String,
    pub at: i64,
    /// The commented text now, in characters; `from == to` once that text was deleted.
    pub from: u32,
    pub to: u32,
    pub resolved: bool,
    /// The comment this one answers; a reply keeps its thread's range.
    pub reply_to: Option<String>,
    /// The spot it is on, for a comment on a page (`from` and `to` are then 0).
    pub spot: Option<Spot>,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    by: String,
    text: String,
    at: i64,
    start: Vec<u8>,
    end: Vec<u8>,
    #[serde(default)]
    resolved: bool,
    #[serde(default)]
    reply_to: Option<String>,
    #[serde(default)]
    spot: Option<Spot>,
}

fn kept(map: &yrs::MapRef, txn: &impl ReadTxn, id: &str) -> Option<Kept> {
    match map.get(txn, id)? {
        Out::Any(Any::String(j)) => crate::json_from_str(&j).ok(),
        _ => None,
    }
}

/// Change `uid`'s comments with `f` and keep the result; returns the update to send the chat.
fn comment_change(
    store: &Store,
    uid: &str,
    now: i64,
    f: impl FnOnce(&yrs::MapRef, &yrs::TextRef, &mut yrs::TransactionMut) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    let prior = store
        .doc(uid)
        .map_err(|e| e.to_string())?
        .ok_or("no such doc")?;
    let doc = load(&prior.state)?;
    // Handles first: `get_or_insert_*` opens its own transaction and would wait on this one.
    let (map, body) = (
        doc.get_or_insert_map(COMMENTS),
        doc.get_or_insert_text(BODY),
    );
    let update = {
        let mut txn = doc.transact_mut();
        f(&map, &body, &mut txn)?;
        txn.encode_update_v1()
    };
    save(
        store,
        uid,
        &prior.chat,
        &prior.title,
        &doc,
        Some(&prior),
        now,
    )?;
    Ok(update)
}

/// Comment `id` by `by` on characters `from..to` of `uid` (a reply to `reply_to` takes that comment's range).
/// Returns the update to send the chat.
#[allow(clippy::too_many_arguments)]
pub fn comment(
    store: &Store,
    uid: &str,
    id: &str,
    by: &str,
    text: &str,
    anchor: Anchor,
    reply_to: Option<&str>,
    now: i64,
) -> Result<Vec<u8>, String> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > COMMENT_MAX {
        return Err(format!("A comment is 1 to {COMMENT_MAX} characters."));
    }
    let on_page = |s: &Spot| s.page < 10_000 && [s.x, s.y].iter().all(|v| (0.0..=1.0).contains(v));
    if matches!(anchor, Anchor::Spot(s) if !on_page(&s)) {
        return Err("that spot is not on a page".into());
    }
    comment_change(store, uid, now, |map, body, txn| {
        let (start, end, spot) = match (reply_to, anchor) {
            (Some(r), _) => {
                let k = kept(map, txn, r).ok_or("no such comment to reply to")?;
                (k.start, k.end, k.spot)
            }
            (None, Anchor::Spot(s)) => (vec![], vec![], Some(s)),
            (None, Anchor::Range(from, to)) => {
                let len = body.len(txn);
                let (from, to) = (from.min(len), to.min(len).max(from.min(len)));
                let at = |i, a| {
                    body.sticky_index(txn, i, a)
                        .map(|x| x.encode_v1())
                        .ok_or("no position there")
                };
                (at(from, Assoc::After)?, at(to, Assoc::Before)?, None)
            }
        };
        let k = Kept {
            by: by.into(),
            text: text.into(),
            at: now,
            start,
            end,
            resolved: false,
            reply_to: reply_to.map(String::from),
            spot,
        };
        let j = crate::json_to_string(&k).map_err(|e| e.to_string())?;
        map.insert(txn, id, j);
        Ok(())
    })
}

/// Mark comment `id` of `uid` resolved or open again. Returns the update to send the chat.
pub fn resolve(
    store: &Store,
    uid: &str,
    id: &str,
    resolved: bool,
    now: i64,
) -> Result<Vec<u8>, String> {
    comment_change(store, uid, now, |map, _, txn| {
        let mut k = kept(map, txn, id).ok_or("no such comment")?;
        k.resolved = resolved;
        let j = crate::json_to_string(&k).map_err(|e| e.to_string())?;
        map.insert(txn, id, j);
        Ok(())
    })
}

/// `uid`'s comments, oldest first, each with the range its text has now.
pub fn comments(store: &Store, uid: &str) -> Result<Vec<Comment>, String> {
    let d = store
        .doc(uid)
        .map_err(|e| e.to_string())?
        .ok_or("no such doc")?;
    let doc = load(&d.state)?;
    let map = doc.get_or_insert_map(COMMENTS);
    let txn = doc.transact();
    let at = |b: &[u8]| {
        StickyIndex::decode_v1(b)
            .ok()
            .and_then(|x| x.get_offset(&txn))
            .map_or(0, |o| o.index)
    };
    let mut out: Vec<Comment> = map
        .keys(&txn)
        .filter_map(|id| {
            let k = kept(&map, &txn, id)?;
            let (from, to) = (at(&k.start), at(&k.end));
            Some(Comment {
                id: id.into(),
                by: k.by,
                text: k.text,
                at: k.at,
                from,
                to: to.max(from),
                resolved: k.resolved,
                reply_to: k.reply_to,
                spot: k.spot,
            })
        })
        .collect();
    out.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
    Ok(out)
}

pub(crate) fn load(state: &[u8]) -> Result<Doc, String> {
    let doc = Doc::new();
    doc.get_or_insert_text(BODY);
    if !state.is_empty() {
        let u = Update::decode_v1(state).map_err(|e| e.to_string())?;
        doc.transact_mut()
            .apply_update(u)
            .map_err(|e| e.to_string())?;
    }
    Ok(doc)
}

fn full(doc: &Doc) -> Vec<u8> {
    doc.transact()
        .encode_state_as_update_v1(&StateVector::default())
}

fn text(doc: &Doc) -> String {
    doc.get_or_insert_text(BODY).get_string(&doc.transact())
}

/// This machine's edit of `uid`: delete `delete` characters at `at`, then insert `insert` there. Returns the update to
/// send the chat. A new uid starts an empty doc of `chat`.
#[allow(clippy::too_many_arguments)]
pub fn edit(
    store: &Store,
    uid: &str,
    chat: &str,
    title: &str,
    at: u32,
    delete: u32,
    insert: &str,
    now: i64,
) -> Result<Vec<u8>, String> {
    let prior = store.doc(uid).map_err(|e| e.to_string())?;
    let doc = load(prior.as_ref().map_or(&[][..], |d| &d.state))?;
    let body = doc.get_or_insert_text(BODY);
    let update = {
        let mut txn = doc.transact_mut();
        let len = body.len(&txn);
        let at = at.min(len);
        body.remove_range(&mut txn, at, delete.min(len - at));
        body.insert(&mut txn, at, insert);
        txn.encode_update_v1()
    };
    save(store, uid, chat, title, &doc, prior.as_ref(), now)?;
    Ok(update)
}

/// An update from another machine for `uid` of `chat`: merged into what is kept here (any order, any repeat).
pub fn apply(
    store: &Store,
    uid: &str,
    chat: &str,
    title: &str,
    update: &[u8],
    now: i64,
) -> Result<(), String> {
    let prior = store.doc(uid).map_err(|e| e.to_string())?;
    if prior.as_ref().is_some_and(|d| d.chat != chat) {
        return Err("that doc belongs to another chat".into());
    }
    let doc = load(prior.as_ref().map_or(&[][..], |d| &d.state))?;
    let u = Update::decode_v1(update).map_err(|e| e.to_string())?;
    doc.transact_mut()
        .apply_update(u)
        .map_err(|e| e.to_string())?;
    save(store, uid, chat, title, &doc, prior.as_ref(), now)
}

/// What this machine already holds of `uid` (empty for a doc it has never seen), sent so a peer answers with [`diff`].
pub fn state_vector(store: &Store, uid: &str) -> Result<Vec<u8>, String> {
    let state = store
        .doc(uid)
        .map_err(|e| e.to_string())?
        .map(|d| d.state)
        .unwrap_or_default();
    Ok(load(&state)?.transact().state_vector().encode_v1())
}

/// Everything of `uid` the holder of state vector `sv` lacks: one merged update, however many edits it covers.
pub fn diff(store: &Store, uid: &str, sv: &[u8]) -> Result<Vec<u8>, String> {
    let state = store
        .doc(uid)
        .map_err(|e| e.to_string())?
        .map(|d| d.state)
        .unwrap_or_default();
    let sv = StateVector::decode_v1(sv).map_err(|e| e.to_string())?;
    Ok(load(&state)?.transact().encode_state_as_update_v1(&sv))
}

/// The whole of `uid` as one update: what a chat that missed this machine's edits is sent.
pub fn full_update(store: &Store, uid: &str) -> Result<Vec<u8>, String> {
    diff(store, uid, &StateVector::default().encode_v1())
}

/// Mark every doc of `chat` to go out whole on the next pump (someone there asked with a doc sync); returns how many.
pub fn resend_chat(store: &Store, chat: &str) -> Result<usize, String> {
    let docs = store.docs(Some(chat), "").map_err(|e| e.to_string())?;
    for d in &docs {
        store.doc_unsent(&d.uid, true).map_err(|e| e.to_string())?;
    }
    Ok(docs.len())
}

impl crate::Api {
    /// `doc_create`: a new shared doc in peer chat `chat` holding `text`; everyone in the chat edits it. Returns its uid.
    pub fn doc_create(&self, chat: String, title: String, text: String) -> crate::R<String> {
        let mut b = [0u8; 12];
        getrandom::fill(&mut b).expect("the OS random source");
        let uid = format!(
            "doc-{}",
            b.iter().map(|x| format!("{x:02x}")).collect::<String>()
        );
        self.doc_change(&uid, &chat, &title, 0, 0, &text)?;
        Ok(uid)
    }

    /// `doc_edit`: delete `delete` characters of doc `uid` at `at`, then insert `insert` there; the chat gets the edit.
    pub fn doc_edit(&self, uid: String, at: u32, delete: u32, insert: String) -> crate::R<()> {
        let d = self
            .store
            .lock()
            .unwrap()
            .doc(&uid)
            .map_err(|e| e.to_string())?;
        let d = d.ok_or("no such doc")?;
        if d.kind == crate::sheets::KIND {
            return Err("a sheet is edited by cell (sheet_set)".into());
        }
        if d.kind != "markdown" {
            return Err(format!("a {} doc is read-only", d.kind));
        }
        self.doc_change(&uid, &d.chat, &d.title, at, delete, &insert)
    }

    /// `doc_comment`: comment on characters `from..to` of doc `uid`, or answer comment `reply_to`; everyone in the
    /// chat sees it, anchored to the text it names however that text moves. Returns the comment's id.
    pub fn doc_comment(
        &self,
        uid: String,
        from: u32,
        to: u32,
        text: String,
        reply_to: Option<String>,
    ) -> crate::R<String> {
        self.doc_comment_on(uid, Anchor::Range(from, to), text, reply_to)
    }

    /// A comment by this person on `anchor` of doc `uid` (or a reply to `reply_to`), sent to the chat; its id.
    pub(crate) fn doc_comment_on(
        &self,
        uid: String,
        anchor: Anchor,
        text: String,
        reply_to: Option<String>,
    ) -> crate::R<String> {
        let mut b = [0u8; 8];
        getrandom::fill(&mut b).expect("the OS random source");
        let id = format!(
            "c-{}",
            b.iter().map(|x| format!("{x:02x}")).collect::<String>()
        );
        let by = self
            .peers()
            .ok()
            .and_then(|p| p.with(|m| Ok::<_, String>(m.me().name.clone())).ok())
            .unwrap_or_else(crate::Api::user_name);
        let now = crate::peers::commands::now_ms();
        let update = comment(
            &self.store.lock().unwrap(),
            &uid,
            &id,
            &by,
            &text,
            anchor,
            reply_to.as_deref(),
            now,
        )?;
        self.doc_send(&uid, update, now)?;
        Ok(id)
    }

    /// `doc_comment_resolve`: mark comment `id` of doc `uid` resolved (or open again); the chat gets it.
    pub fn doc_comment_resolve(&self, uid: String, id: String, resolved: bool) -> crate::R<()> {
        let now = crate::peers::commands::now_ms();
        let update = resolve(&self.store.lock().unwrap(), &uid, &id, resolved, now)?;
        self.doc_send(&uid, update, now)
    }

    /// `doc_comments`: doc `uid`'s comments, oldest first, each with the range its text has now.
    pub fn doc_comments(&self, uid: String) -> crate::R<Vec<Comment>> {
        comments(&self.store.lock().unwrap(), &uid)
    }

    /// `doc_cursor`: where this person is in doc `uid` (`at` the cursor, `len` characters selected; `at: None` when
    /// they leave it), for whoever in its chat is online now (`peer://doc_cursor`). Nothing is kept or logged; with
    /// peer chats off there is no one to tell, and that is not an error.
    pub fn doc_cursor(&self, uid: String, at: Option<u32>, len: u32) -> crate::R<()> {
        let d = self
            .store
            .lock()
            .unwrap()
            .doc(&uid)
            .map_err(|e| e.to_string())?;
        let d = d.ok_or("no such doc")?;
        let Ok(peers) = self.peers() else {
            return Ok(());
        };
        let now = crate::peers::commands::now_ms();
        peers.with(|m| m.doc_cursor(&d.chat, &uid, at, len, now))
    }

    /// Send an update of `uid` kept here to its chat; a chat that is not live now gets the whole doc when it is.
    pub(crate) fn doc_send(&self, uid: &str, update: Vec<u8>, now: i64) -> crate::R<()> {
        let d = {
            let s = self.store.lock().unwrap();
            s.doc_unsent(uid, true).map_err(|e| e.to_string())?;
            s.doc(uid)
                .map_err(|e| e.to_string())?
                .ok_or("no such doc")?
        };
        let sent = self
            .peers()
            .and_then(|p| p.with(|m| m.doc_update(&d.chat, uid, &d.title, &update, now)))
            .is_ok();
        if sent {
            let _ = self.store.lock().unwrap().doc_unsent(uid, false);
        }
        Ok(())
    }

    /// Edit here, then send it; a chat that is not live now gets the whole doc when it is (the peer pump).
    fn doc_change(
        &self,
        uid: &str,
        chat: &str,
        title: &str,
        at: u32,
        delete: u32,
        insert: &str,
    ) -> crate::R<()> {
        let now = crate::peers::commands::now_ms();
        let update = edit(
            &self.store.lock().unwrap(),
            uid,
            chat,
            title,
            at,
            delete,
            insert,
            now,
        )?;
        self.doc_send(uid, update, now)
    }
}

pub(crate) fn save(
    store: &Store,
    uid: &str,
    chat: &str,
    title: &str,
    doc: &Doc,
    prior: Option<&SharedDoc>,
    now: i64,
) -> Result<(), String> {
    // The kind travels inside the doc, so a machine that first hears of it from an update files it right.
    let meta = doc.get_or_insert_map(META);
    let kind = match meta.get(&doc.transact(), "kind") {
        Some(yrs::Out::Any(Any::String(k))) => k.to_string(),
        _ => prior.map_or("markdown", |d| &d.kind).to_string(),
    };
    store
        .doc_put(&SharedDoc {
            uid: uid.into(),
            chat: prior.map_or(chat, |d| &d.chat).into(),
            title: title.into(),
            kind: kind.clone(),
            state: full(doc),
            text: if kind == crate::sheets::KIND {
                crate::sheets::tsv(doc)
            } else {
                text(doc)
            },
            updated_at: now,
        })
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_edits_on_two_machines_converge_from_state_vector_diffs() {
        let (a, b) = (Store::memory_db().unwrap(), Store::memory_db().unwrap());
        let first = edit(&a, "d1", "chat-1", "Plan", 0, 0, "ship friday", 1).unwrap();
        apply(&b, "d1", "chat-1", "Plan", &first, 2).unwrap();
        assert_eq!(b.doc("d1").unwrap().unwrap().text, "ship friday");

        // Both edit while apart: each only sends what the other lacks.
        edit(&a, "d1", "chat-1", "Plan", 0, 0, "We ", 3).unwrap();
        edit(&b, "d1", "chat-1", "Plan", 11, 0, " at noon", 3).unwrap();
        let to_b = diff(&a, "d1", &state_vector(&b, "d1").unwrap()).unwrap();
        let to_a = diff(&b, "d1", &state_vector(&a, "d1").unwrap()).unwrap();
        apply(&a, "d1", "chat-1", "Plan", &to_a, 4).unwrap();
        apply(&b, "d1", "chat-1", "Plan", &to_b, 4).unwrap();
        apply(&b, "d1", "chat-1", "Plan", &to_b, 5).unwrap();
        let (ta, tb) = (
            a.doc("d1").unwrap().unwrap().text,
            b.doc("d1").unwrap().unwrap().text,
        );
        assert_eq!(ta, tb, "both machines read the same doc");
        assert_eq!(ta, "We ship friday at noon");
        assert!(to_b.len() < full(&load(&a.doc("d1").unwrap().unwrap().state).unwrap()).len());
    }

    #[test]
    fn comments_ride_the_doc_and_their_range_moves_with_the_text() {
        let (a, b) = (Store::memory_db().unwrap(), Store::memory_db().unwrap());
        let swap = |from: &Store, to: &Store| {
            let u = diff(from, "d1", &state_vector(to, "d1").unwrap()).unwrap();
            apply(to, "d1", "chat-1", "Plan", &u, 9).unwrap();
        };
        edit(&a, "d1", "chat-1", "Plan", 0, 0, "ship friday at noon", 1).unwrap();
        swap(&a, &b);
        // Apart: Ada comments on "friday" while Bo types before it.
        comment(
            &a,
            "d1",
            "c1",
            "Ada",
            "Too soon?",
            Anchor::Range(5, 11),
            None,
            2,
        )
        .unwrap();
        edit(&b, "d1", "chat-1", "Plan", 0, 0, "We ", 2).unwrap();
        swap(&a, &b);
        swap(&b, &a);
        let (ca, cb) = (comments(&a, "d1").unwrap(), comments(&b, "d1").unwrap());
        assert_eq!(ca, cb, "both machines read the same comments");
        let text = a.doc("d1").unwrap().unwrap().text;
        assert_eq!(
            text, "We ship friday at noon",
            "comments are not the doc's text"
        );
        assert_eq!(&text[ca[0].from as usize..ca[0].to as usize], "friday");
        assert_eq!(
            (ca[0].by.as_str(), ca[0].text.as_str(), ca[0].resolved),
            ("Ada", "Too soon?", false)
        );
        // A reply keeps its thread's range; resolving on one machine reaches the other.
        comment(
            &b,
            "d1",
            "c2",
            "Bo",
            "Monday then.",
            Anchor::Range(0, 0),
            Some("c1"),
            3,
        )
        .unwrap();
        resolve(&b, "d1", "c1", true, 4).unwrap();
        swap(&b, &a);
        let ca = comments(&a, "d1").unwrap();
        assert_eq!(ca.len(), 2);
        assert!(ca[0].resolved);
        assert_eq!(
            (ca[1].reply_to.as_deref(), ca[1].from, ca[1].to),
            (Some("c1"), 8, 14)
        );
        // The commented text deleted: the comment stays, its range empty.
        edit(&a, "d1", "chat-1", "Plan", 8, 7, "", 5).unwrap();
        let ca = comments(&a, "d1").unwrap();
        assert_eq!(ca[0].from, ca[0].to);
        // Refused: empty or too long, a reply to nothing, a doc that is not there.
        let long = "x".repeat(COMMENT_MAX + 1);
        assert!(comment(&a, "d1", "c3", "Ada", "  ", Anchor::Range(0, 1), None, 6).is_err());
        assert!(comment(&a, "d1", "c3", "Ada", &long, Anchor::Range(0, 1), None, 6).is_err());
        assert!(comment(
            &a,
            "d1",
            "c3",
            "Ada",
            "hi",
            Anchor::Range(0, 1),
            Some("nope"),
            6
        )
        .is_err());
        assert!(comment(&a, "nope", "c3", "Ada", "hi", Anchor::Range(0, 1), None, 6).is_err());
        assert!(resolve(&a, "d1", "nope", true, 6).is_err());
        assert_eq!(comments(&a, "d1").unwrap().len(), 2);
    }

    #[test]
    fn a_cursor_with_peer_chats_off_tells_no_one_and_keeps_nothing() {
        let api = api();
        let uid = api
            .doc_create("chat-1".into(), "Notes".into(), "hi".into())
            .unwrap();
        let before = api.store.lock().unwrap().doc(&uid).unwrap();
        api.doc_cursor(uid.clone(), Some(1), 0).unwrap();
        api.doc_cursor(uid.clone(), None, 0).unwrap();
        assert_eq!(
            api.store.lock().unwrap().doc(&uid).unwrap(),
            before,
            "a cursor is never kept"
        );
        assert!(api.doc_cursor("doc-nope".into(), Some(0), 0).is_err());
    }

    #[test]
    fn a_comment_made_here_is_listed_and_waits_to_go_out_with_its_doc() {
        let api = api();
        let uid = api
            .doc_create("chat-1".into(), "Notes".into(), "first line".into())
            .unwrap();
        api.store.lock().unwrap().doc_unsent(&uid, false).unwrap();
        let id = api
            .doc_comment(uid.clone(), 0, 5, "Say more".into(), None)
            .unwrap();
        let listed = api.doc_comments(uid.clone()).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(
            (
                listed[0].id.as_str(),
                listed[0].by.clone(),
                listed[0].from,
                listed[0].to
            ),
            (id.as_str(), crate::Api::user_name(), 0, 5)
        );
        assert_eq!(
            api.store.lock().unwrap().docs_unsent().unwrap().len(),
            1,
            "the comment goes out with the doc"
        );
        api.doc_comment_resolve(uid.clone(), id, true).unwrap();
        assert!(api.doc_comments(uid).unwrap()[0].resolved);
    }

    fn api() -> crate::Api {
        let (hub, _asks) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Auto);
        crate::Api {
            store: std::sync::Arc::new(sequence_core::sync::Mutex::new(
                Store::memory_db().unwrap(),
            )),
            trace_db_path: None,
            hub,
            socket: std::path::PathBuf::new(),
            runs: std::sync::Arc::default(),
            events: std::sync::Arc::new(crate::NoEvents),
            live: Default::default(),
        }
    }

    #[test]
    fn a_doc_edited_while_its_chat_is_not_live_waits_to_go_out_whole() {
        let api = api();
        let uid = api
            .doc_create("chat-1".into(), "Notes".into(), "first line".into())
            .unwrap();
        api.doc_edit(uid.clone(), 10, 0, ", then more".into())
            .unwrap();
        let listed = api.store.lock().unwrap().docs(None, "then").unwrap();
        assert_eq!(
            (listed.len(), listed[0].text.as_str()),
            (1, "first line, then more")
        );
        assert!(api.doc_edit("doc-nope".into(), 0, 0, "x".into()).is_err());
        // Peer chats are not started: the edit is kept here and marked for the pump, which sends the whole doc.
        let s = api.store.lock().unwrap();
        let unsent = s.docs_unsent().unwrap();
        assert_eq!(
            unsent.iter().map(|d| d.uid.as_str()).collect::<Vec<_>>(),
            [uid.as_str()]
        );
        let other = Store::memory_db().unwrap();
        apply(
            &other,
            &uid,
            "chat-1",
            "Notes",
            &full_update(&s, &uid).unwrap(),
            9,
        )
        .unwrap();
        assert_eq!(
            other.doc(&uid).unwrap().unwrap().text,
            "first line, then more"
        );
        s.doc_unsent(&uid, false).unwrap();
        assert!(s.docs_unsent().unwrap().is_empty());
    }

    #[test]
    fn a_doc_sync_marks_only_that_chats_docs_to_go_out_whole() {
        let s = Store::memory_db().unwrap();
        for (uid, chat) in [("d1", "c1"), ("d2", "c1"), ("d3", "c2")] {
            edit(&s, uid, chat, "T", 0, 0, "x", 1).unwrap();
        }
        assert_eq!(resend_chat(&s, "c1").unwrap(), 2);
        let mut unsent: Vec<String> = s
            .docs_unsent()
            .unwrap()
            .into_iter()
            .map(|d| d.uid)
            .collect();
        unsent.sort();
        assert_eq!(unsent, ["d1", "d2"]);
        assert_eq!(resend_chat(&s, "nobody").unwrap(), 0);
    }

    #[test]
    fn the_library_finds_docs_by_text_and_a_doc_stays_in_its_chat() {
        let s = Store::memory_db().unwrap();
        edit(
            &s,
            "d1",
            "chat-1",
            "Pricing",
            0,
            0,
            "Free tier capped at 3 seats",
            1,
        )
        .unwrap();
        edit(&s, "d2", "chat-2", "Hiring", 0, 0, "Two engineers in Q1", 2).unwrap();
        edit(&s, "d1", "chat-1", "Pricing", 20, 1, "5", 3).unwrap();
        let found = s.docs(None, "seats").unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].text, "Free tier capped at 5 seats");
        assert_eq!(s.docs(Some("chat-2"), "").unwrap()[0].title, "Hiring");
        let other = edit(&s, "dx", "chat-2", "X", 0, 0, "x", 4).unwrap();
        assert!(
            apply(&s, "dx", "chat-1", "X", &other, 5).is_err(),
            "an update cannot move a doc to another chat"
        );
        assert!(apply(&s, "d1", "chat-1", "Pricing", b"not an update", 6).is_err());
    }
}
