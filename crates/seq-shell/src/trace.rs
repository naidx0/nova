//! The Trace page's commands (docs/TRACE.md, docs/CORE-API.md "Trace"): the documents a thread's agents wrote with their
//! verdicts, one document's whole trace, and the kept copy of a step's output. Thin wrappers over
//! `sequence_core::proofdb`, which builds and tests the records; arguments are snake_case on the wire. Each runs off the
//! main thread, since a long thread's trace reads thousands of stored events.
use super::{e, Api, R};
use sequence_core::proof;
use sequence_core::proof::DocProof;
use sequence_core::proof::ThreadFacts;
use sequence_core::proofdb::{ProofReader, StepOutput, ThreadProof, ThreadSnapshot};
#[cfg(test)]
use sequence_core::sync::Mutex;

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
    crate::rt::spawn_blocking(f).await.map_err(e)?
}

impl Api {
    /// The documents of a thread and of the side threads it started, newest change first, each with its verdict.
    pub async fn proof_for_thread(&self, thread_id: i64) -> R<ThreadProof> {
        let store = self.store.clone();
        let path = self.trace_db_path.clone();
        blocking(move || {
            let Some(path) = path else {
                let s = store.lock().unwrap();
                let snapshots = s
                    .thread_tree(thread_id)
                    .map_err(e)?
                    .into_iter()
                    .map(|(id, title)| (id, title, s.thread_snapshot(id)))
                    .collect();
                return build_thread_proof(thread_id, snapshots);
            };
            let reader = ProofReader::open(path).map_err(e)?;
            reader.proof_for_thread(thread_id).map_err(e)
        })
        .await
    }
}

// The reader returns owned raw rows; parsing and verdict construction happen after its read transaction ends.
fn build_thread_proof(
    thread_id: i64,
    snapshots: Vec<(
        i64,
        String,
        std::result::Result<Option<ThreadSnapshot>, sequence_core::proofdb::SnapshotError>,
    )>,
) -> R<ThreadProof> {
    let mut docs = Vec::new();
    let mut missing = Vec::new();
    for (id, title, facts) in snapshots {
        match facts {
            Ok(Some(snapshot)) => {
                let facts = snapshot.into_facts();
                docs.extend(proof::build_docs(&facts).into_iter().map(DocProof::summary));
            }
            Ok(None) => {}
            Err(err) => missing.push(sequence_core::proofdb::Missing {
                thread_id: id,
                title,
                why: err.to_string(),
            }),
        }
    }
    docs.sort_by(|a, b| b.last_at.cmp(&a.last_at).then(a.doc.cmp(&b.doc)));
    Ok(ThreadProof {
        thread_id,
        docs,
        missing,
    })
}

impl Api {
    /// One document's trace: the steps that produced it, the evidence and the verdict of each claim. `doc` is the id the list
    /// gave (`f:<path>` or `a:<key>`); `null` when the thread has no such document.
    pub async fn proof_for_doc(&self, thread_id: i64, doc: String) -> R<Option<DocProof>> {
        let store = self.store.clone();
        let path = self.trace_db_path.clone();
        blocking(move || {
            let snapshot = match path {
                Some(path) => ProofReader::open(path)
                    .map_err(e)?
                    .thread_snapshot(thread_id)
                    .map_err(e)?,
                None => store
                    .lock()
                    .unwrap()
                    .thread_snapshot(thread_id)
                    .map_err(e)?,
            };
            let facts: Option<ThreadFacts> = snapshot.map(|snapshot| snapshot.into_facts());
            Ok(
                facts
                    .and_then(|facts| proof::build_docs(&facts).into_iter().find(|d| d.doc == doc)),
            )
        })
        .await
    }

    /// The kept copy of an output: `step` is an evidence item's step (`m<id>`) or gate run (`g<id>`). `null` when nothing was
    /// kept (a step from before the proof store, or one that printed nothing).
    pub async fn proof_output(&self, thread_id: i64, step: String) -> R<Option<StepOutput>> {
        let key = parse_key(&step)?;
        let store = self.store.clone();
        let path = self.trace_db_path.clone();
        blocking(move || {
            let output = {
                match path {
                    Some(path) => {
                        let reader = ProofReader::open(path).map_err(e)?;
                        match key {
                            Key::Step(m) => return reader.step_output(thread_id, m).map_err(e),
                            Key::Gate(g) => reader.gate_output_raw(g).map_err(e)?,
                        }
                    }
                    None => {
                        let s = store.lock().unwrap();
                        match key {
                            Key::Step(m) => return s.step_output(thread_id, m).map_err(e),
                            Key::Gate(g) => s.gate_output_raw(g).map_err(e)?,
                        }
                    }
                }
            };
            Ok(output.map(|text| {
                let text = proof::redact(&text);
                StepOutput {
                    bytes: text.len() as u64,
                    sha256: proof::sha256_hex(text.as_bytes()),
                    output_sha256: None,
                    output_bytes: None,
                    cut: false,
                    scrubbed: true,
                    text,
                }
            }))
        })
        .await
    }
}

#[derive(Debug, PartialEq)]
enum Key {
    Step(i64),
    Gate(i64),
}

/// `m<message id>` or `g<gate run id>`, nothing else.
fn parse_key(step: &str) -> R<Key> {
    let num = |s: &str| s.parse::<i64>().ok().filter(|n| *n > 0);
    match (step.get(..1), step.get(1..).and_then(num)) {
        (Some("m"), Some(n)) => Ok(Key::Step(n)),
        (Some("g"), Some(n)) => Ok(Key::Gate(n)),
        _ => Err(format!("Not a step of a trace: {step}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_output_is_asked_for_by_a_step_or_a_gate_key_only() {
        assert_eq!(parse_key("m42"), Ok(Key::Step(42)));
        assert_eq!(parse_key("g7"), Ok(Key::Gate(7)));
        for bad in ["", "m", "m0", "m-1", "x12", "m12;", "g 1", "42"] {
            assert!(parse_key(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn trace_facts_are_owned_after_the_store_lock_is_released() {
        let store = Mutex::new(sequence_core::store::Store::memory_db().unwrap());
        let thread = store
            .lock()
            .unwrap()
            .create_thread("trace", "claude", None)
            .unwrap();
        let snapshot = store
            .lock()
            .unwrap()
            .thread_snapshot(thread)
            .unwrap()
            .unwrap();

        // A concurrent writer can acquire the connection while the snapshot is consumed.
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    store
                        .lock()
                        .unwrap()
                        .add_message(thread, "user", "text", "after snapshot")
                        .unwrap();
                })
                .join()
                .unwrap();
        });
        let facts = snapshot.into_facts();
        assert!(facts.logged.is_empty());
        assert_eq!(proof::build_docs(&facts).len(), 0);
        assert_eq!(
            store
                .lock()
                .unwrap()
                .thread_facts(thread)
                .unwrap()
                .unwrap()
                .logged
                .len(),
            1
        );
    }
}
