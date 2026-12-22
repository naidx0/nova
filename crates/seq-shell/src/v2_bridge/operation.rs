//! The caller holds the operation's lock through dispatch. A receipt is local to this store.
use super::*;
use serde_json::{json, Value};

pub struct Operation {
    key: String,
    stamp: String,
}

impl Operation {
    pub fn new(id: &str, method: &str, params: &Value) -> R<Self> {
        if id.trim().is_empty() || id.len() > 128 {
            return Err("Invalid operation_id".into());
        }
        Ok(Self {
            key: format!("desktop.receipt.{id}"),
            stamp: sequence_core::ids::deterministic_uuid(method, &params.to_string())
                .compact_hex(),
        })
    }

    pub fn send(&self, api: &Api, req: V2PromptRequest) -> R<String> {
        api.submit_prompt_inner(req.clone(), None, None, Some(req), Some(self))?
            .map(|(tid, _)| tid.to_string())
            .ok_or_else(|| "A turn is already starting on this thread.".into())
    }

    pub fn action(self, api: &Api, thread: &str, action: V2ThreadAction) -> R<()> {
        apply_thread_action(
            &api.store,
            api.events.as_ref(),
            parse_thread_id(thread)?,
            action,
            Some(self),
        )
    }

    pub fn receipt(&self, s: &Store) -> R<Option<Value>> {
        let Some(raw) = s.kv(&self.key).map_err(crate::e)? else {
            return Ok(None);
        };
        let saved: Value = crate::json_from_str(&raw).map_err(crate::e)?;
        if saved["stamp"] != self.stamp {
            return Err("This operation_id belongs to another request.".into());
        }
        saved
            .get("result")
            .cloned()
            .map(Some)
            .ok_or_else(|| "Delivery is uncertain. Check the thread before sending again.".into())
    }

    pub fn enqueue(
        &self,
        db: &Store,
        events: &dyn Events,
        tid: i64,
        text: &str,
        reply: impl FnOnce(&sequence_core::turnqueue::QueueItem) -> Value,
    ) -> R<sequence_core::turnqueue::QueueItem> {
        db.queue_transaction(|| {
            let item = match db.queue_add(tid, text) {
                Ok(item) => item,
                Err(err) if err.code != "store" => return Ok(Err(err.message)),
                Err(err) => return Err(err.message),
            };
            self.record(db, reply(&item))?;
            Ok(Ok(item))
        })
        .inspect_err(|err| crate::save_failed(events, tid, err))?
    }

    pub(super) fn record(&self, s: &Store, result: Value) -> R<()> {
        s.set_kv(
            &self.key,
            &json!({"stamp":self.stamp,"result":result}).to_string(),
        )
        .map_err(crate::e)
    }

    /// An approval channel or peer cannot join SQLite's transaction. Persist intent first.
    /// If interrupted, never issue the effect again or report an unconfirmed success.
    pub fn deliver(
        &self,
        api: &Api,
        tid: i64,
        words: &Value,
        send: impl FnOnce() -> R<Value>,
    ) -> R<Value> {
        let mut entry = json!({"stamp":self.stamp,"thread":tid,"words":words});
        let save = |v: &Value| {
            api.store
                .guard()
                .set_kv(&self.key, &v.to_string())
                .map_err(|err| {
                    crate::save_failed(api.events.as_ref(), tid, &err.to_string());
                    err.to_string()
                })
        };
        save(&entry)?;
        let result = send()?;
        entry["result"] = result.clone();
        save(&entry)?;
        Ok(result)
    }
}
