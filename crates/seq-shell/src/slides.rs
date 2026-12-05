//! Shared slides (#1677): a deck is a PDF shared in a trusted chat, read-only, that everyone comments on. The PDF goes
//! out as a chat file (content addressed, fetched by whoever opens it); the deck is a shared doc of kind `slides`
//! whose `meta` names the file's hash, so its comments, each on a spot of a page ([`crate::docs::Spot`]), merge, sync
//! and catch up like a text doc's. Nothing edits the PDF; a new version is a new deck.
use crate::docs::{load, save, Anchor, Spot, META};
use sequence_core::store::Store;
use yrs::{Any, Map, Out, Transact};

/// `shared_docs.kind` of a deck, also kept in the doc (`meta.kind`) so it syncs.
pub const KIND: &str = "slides";

/// A new deck `uid` of `chat` showing the PDF with hash `pdf`. Returns the update to send the chat.
pub fn create(
    store: &Store,
    uid: &str,
    chat: &str,
    title: &str,
    pdf: &str,
    now: i64,
) -> Result<Vec<u8>, String> {
    if store.doc(uid).map_err(|e| e.to_string())?.is_some() {
        return Err("that doc is already there".into());
    }
    if pdf.len() != 64 || !pdf.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("that is not a file hash".into());
    }
    let doc = load(&[])?;
    let meta = doc.get_or_insert_map(META);
    let update = {
        let mut txn = doc.transact_mut();
        meta.insert(&mut txn, "kind", KIND);
        meta.insert(&mut txn, "pdf", pdf);
        txn.encode_update_v1()
    };
    save(store, uid, chat, title, &doc, None, now)?;
    Ok(update)
}

/// The hash of the PDF deck `uid` shows.
pub fn pdf(store: &Store, uid: &str) -> Result<String, String> {
    let d = store
        .doc(uid)
        .map_err(|e| e.to_string())?
        .ok_or("no such deck")?;
    if d.kind != KIND {
        return Err("that doc is not a deck".into());
    }
    let doc = load(&d.state)?;
    let meta = doc.get_or_insert_map(META);
    let hash = match meta.get(&doc.transact(), "pdf") {
        Some(Out::Any(Any::String(h))) => Ok(h.to_string()),
        _ => Err("that deck names no file".to_string()),
    };
    hash
}

impl crate::Api {
    /// `slides_create`: share the PDF at `path` in peer chat `chat` as a deck everyone there comments on. Returns its
    /// uid. The file must be a PDF (`.pdf`) within the chat's file size; it goes out as a chat file (`peer_share`).
    pub fn slides_create(&self, chat: String, title: String, path: String) -> crate::R<String> {
        let bytes = std::fs::read(&path).map_err(|e| format!("could not read {path}: {e}"))?;
        if !bytes.starts_with(b"%PDF-") || bytes.len() as u64 > seq_peer::blob::MAX_BLOB {
            return Err("a deck is a PDF of at most the chat's file size".into());
        }
        let now = crate::peers::commands::now_ms();
        let file = std::path::Path::new(&path);
        self.peers()?.with(|m| m.share_file(&chat, file, now))?;
        let hash = seq_peer::blob::file_hash(&bytes);
        let mut b = [0u8; 12];
        getrandom::fill(&mut b).expect("the OS random source");
        let uid = format!(
            "slides-{}",
            b.iter().map(|x| format!("{x:02x}")).collect::<String>()
        );
        let update = create(&self.store.lock().unwrap(), &uid, &chat, &title, &hash, now)?;
        self.doc_send(&uid, update, now)?;
        Ok(uid)
    }

    /// `slides_read`: deck `uid`: `{title, chat, pdf}`, `pdf` the file's hash (`peer_fetch_file` gets it here).
    pub fn slides_read(&self, uid: String) -> crate::R<serde_json::Value> {
        let s = self.store.lock().unwrap();
        let hash = pdf(&s, &uid)?;
        let d = s
            .doc(&uid)
            .map_err(|e| e.to_string())?
            .ok_or("no such deck")?;
        Ok(serde_json::json!({ "title": d.title, "chat": d.chat, "pdf": hash }))
    }

    /// `slides_comment`: comment on spot (`x`, `y`, 0 to 1 from the top left) of page `page` of deck `uid`, or answer
    /// comment `reply_to`; listed by `doc_comments`. Returns the comment's id.
    pub fn slides_comment(
        &self,
        uid: String,
        page: u32,
        x: f32,
        y: f32,
        text: String,
        reply_to: Option<String>,
    ) -> crate::R<String> {
        pdf(&self.store.lock().unwrap(), &uid)?;
        self.doc_comment_on(uid, Anchor::Spot(Spot { page, x, y }), text, reply_to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docs::{apply, comment, comments, diff, state_vector};

    const PDF: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

    fn spot(page: u32, x: f32, y: f32) -> Anchor {
        Anchor::Spot(Spot { page, x, y })
    }

    #[test]
    fn a_deck_reaches_another_machine_and_both_comment_on_its_pages() {
        let (a, b) = (Store::memory_db().unwrap(), Store::memory_db().unwrap());
        let first = create(&a, "k1", "chat-1", "Q3 review", PDF, 1).unwrap();
        apply(&b, "k1", "chat-1", "Q3 review", &first, 2).unwrap();
        assert_eq!(b.doc("k1").unwrap().unwrap().kind, KIND);
        assert_eq!(
            pdf(&b, "k1").unwrap(),
            PDF,
            "the other machine knows which file to fetch"
        );
        // Apart: Ada comments on page 2, Bo on page 5 and answers Ada once he has hers.
        comment(
            &a,
            "k1",
            "c1",
            "Ada",
            "Wrong total",
            spot(2, 0.5, 0.25),
            None,
            3,
        )
        .unwrap();
        comment(
            &b,
            "k1",
            "c2",
            "Bo",
            "Add a chart",
            spot(5, 0.0, 1.0),
            None,
            3,
        )
        .unwrap();
        let swap = |from: &Store, to: &Store| {
            let u = diff(from, "k1", &state_vector(to, "k1").unwrap()).unwrap();
            apply(to, "k1", "chat-1", "Q3 review", &u, 9).unwrap();
        };
        swap(&a, &b);
        comment(
            &b,
            "k1",
            "c3",
            "Bo",
            "Fixed",
            spot(0, 0.0, 0.0),
            Some("c1"),
            4,
        )
        .unwrap();
        swap(&b, &a);
        let (ca, cb) = (comments(&a, "k1").unwrap(), comments(&b, "k1").unwrap());
        assert_eq!(ca, cb);
        let on: Vec<(&str, Option<Spot>)> = ca.iter().map(|c| (c.id.as_str(), c.spot)).collect();
        let s = |page, x, y| Some(Spot { page, x, y });
        assert_eq!(
            on,
            [
                ("c1", s(2, 0.5, 0.25)),
                ("c2", s(5, 0.0, 1.0)),
                ("c3", s(2, 0.5, 0.25))
            ]
        );
        // Refused: a spot off the page, a bad hash, a deck twice, a text doc read as a deck.
        assert!(comment(&a, "k1", "c4", "Ada", "x", spot(1, 1.5, 0.0), None, 5).is_err());
        assert!(comment(&a, "k1", "c4", "Ada", "x", spot(1, f32::NAN, 0.0), None, 5).is_err());
        assert!(create(&a, "k2", "chat-1", "T", "not-a-hash", 1).is_err());
        assert!(create(&a, "k1", "chat-1", "T", PDF, 1).is_err());
        crate::docs::edit(&a, "d1", "chat-1", "Notes", 0, 0, "x", 1).unwrap();
        assert!(pdf(&a, "d1").is_err());
    }

    #[test]
    fn a_deck_is_read_only_and_needs_a_pdf_and_a_live_chat() {
        let (hub, _asks) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Auto);
        let api = crate::Api {
            store: std::sync::Arc::new(sequence_core::sync::Mutex::new(
                Store::memory_db().unwrap(),
            )),
            trace_db_path: None,
            hub,
            socket: std::path::PathBuf::new(),
            runs: std::sync::Arc::default(),
            events: std::sync::Arc::new(crate::NoEvents),
            live: Default::default(),
        };
        create(&api.store.lock().unwrap(), "k1", "chat-1", "Deck", PDF, 1).unwrap();
        assert_eq!(api.slides_read("k1".into()).unwrap()["pdf"], PDF);
        assert!(
            api.doc_edit("k1".into(), 0, 0, "x".into()).is_err(),
            "a deck is read-only"
        );
        let id = api
            .slides_comment("k1".into(), 3, 0.1, 0.9, "Typo".into(), None)
            .unwrap();
        assert_eq!(api.doc_comments("k1".into()).unwrap()[0].id, id);
        let dir = tempfile::tempdir().unwrap();
        let (txt, deck) = (dir.path().join("notes.pdf"), dir.path().join("deck.pdf"));
        std::fs::write(&txt, "not a pdf").unwrap();
        std::fs::write(&deck, "%PDF-1.7\n%%EOF").unwrap();
        let make = |p: &std::path::Path| {
            api.slides_create("chat-1".into(), "D".into(), p.to_string_lossy().into())
        };
        assert!(make(&txt).unwrap_err().contains("PDF"));
        assert!(
            make(&deck).is_err(),
            "with peer chats off there is no chat to share it in"
        );
    }
}
