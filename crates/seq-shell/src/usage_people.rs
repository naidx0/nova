//! Shared usage (multiplayer slice 4): who ran what on whose plan. Each run's usage is stamped with who asked its prompt
//! (the author on the prompt message: a guest in the owner's shared thread, or nobody for the device's owner), and the
//! account it ran on stays the plan it counts against. `Api::usage_by_person` is what the Usage page shows.

use crate::Api;
use sequence_core::store::Store;
use sequence_core::sync::Mutex;
use serde::Serialize;
use std::sync::Arc;

/// One row of "who ran what on whose plan": the person who asked (`None`: you, the device's owner), the account the
/// runs went on (its label too: the plan they count against), and what they used.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonUsage {
    pub person: Option<String>,
    pub provider: String,
    pub account_id: String,
    pub account_label: String,
    pub runs: u64,
    pub tokens: u64,
    pub cost_usd: f64,
}

/// Stamps the run's session with who asked the thread's latest prompt, from that prompt's time on (called on each usage
/// event of a run, so the stamp is in before the event is counted).
pub(crate) fn stamp_speaker(
    store: &Arc<Mutex<Store>>,
    usage: &Arc<Mutex<seq_usage::Usage>>,
    thread_id: i64,
    session_id: &str,
) {
    if session_id.is_empty() {
        return;
    }
    let asked = store
        .lock()
        .unwrap()
        .last_prompt_author(thread_id)
        .ok()
        .flatten();
    if let Some((who, since)) = asked {
        if let Err(err) =
            usage
                .lock()
                .unwrap()
                .set_session_speaker(session_id, since, who.as_deref())
        {
            eprintln!("[live] failed to stamp who asked the run: {err}");
        }
    }
}

/// The rows from `usage` between `from` and `to` (ms), each account named from `accounts` (its id when it is not one).
pub fn usage_by_person_from(
    usage: &seq_usage::Usage,
    accounts: &[seq_accounts::Account],
    from: i64,
    to: i64,
) -> seq_usage::Result<Vec<PersonUsage>> {
    Ok(usage
        .by_speaker(from, to)?
        .into_iter()
        .map(|r| PersonUsage {
            account_label: accounts
                .iter()
                .find(|a| a.id == r.account_id)
                .map_or_else(|| r.account_id.clone(), |a| a.label.clone()),
            person: r.speaker,
            provider: r.provider,
            account_id: r.account_id,
            runs: r.events,
            tokens: r.input + r.output + r.cache_write + r.cache_read,
            cost_usd: r.cost_usd,
        })
        .collect())
}

impl Api {
    /// Who ran what on whose plan between `from` and `to` (ms since the epoch): a row per person, provider and account,
    /// the most spent first. Empty before `usage.db` exists.
    pub fn usage_by_person(&self, from: i64, to: i64) -> crate::R<Vec<PersonUsage>> {
        let (data, home) = match self.live.get() {
            Some(l) => (l.data.clone(), l.home.clone()),
            None => (crate::live::data_dir(), crate::live::user_home()),
        };
        let path = data.join("usage.db");
        if !path.exists() {
            return Ok(Vec::new());
        }
        let e = |x: &dyn std::fmt::Display| x.to_string();
        let usage = seq_usage::Usage::open_read_only(&path, jiff::tz::TimeZone::system())
            .map_err(|x| e(&x))?;
        let accounts = seq_accounts::Accounts::open(data, home)
            .and_then(|a| a.list())
            .unwrap_or_default();
        usage_by_person_from(&usage, &accounts, from, to).map_err(|x| e(&x))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A guest's prompt in the owner's shared thread runs on the owner's account: its usage counts against the owner's
    /// plan (the owner's account), and the row names the guest. The owner's own prompt before it stays the owner's.
    #[test]
    fn a_guest_run_on_the_owners_plan_counts_against_the_owner_and_names_the_guest() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(Mutex::new(
            Store::open(dir.path().join("sequence.db")).unwrap(),
        ));
        let usage = Arc::new(Mutex::new(
            seq_usage::Usage::open(dir.path().join("usage.db"), jiff::tz::TimeZone::UTC).unwrap(),
        ));
        let thread = store
            .lock()
            .unwrap()
            .create_thread("Shared", "claude", None)
            .unwrap();
        let run = |input: u64| seq_usage::RunUsage {
            provider: "claude".into(),
            account_id: "acc_claude_owner".into(),
            session_id: "sess-1".into(),
            project: String::new(),
            model: "claude-sonnet-4-6".into(),
            ts: jiff::Timestamp::now().as_millisecond() + 1,
            input,
            output: 10,
            cache_write: 0,
            cache_read: 0,
            reasoning: 0,
            request_id: None,
            task_class: seq_usage::RunClass::ChatTurn,
        };
        // The owner asks, then the guest Ana asks in the same session; each run's usage comes after its prompt.
        for (who, input) in [(None, 100), (Some("Ana"), 900)] {
            store
                .lock()
                .unwrap()
                .add_run_message_by("r", thread, "user", "text", "hi", who)
                .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(5));
            stamp_speaker(&store, &usage, thread, "sess-1");
            assert!(usage.lock().unwrap().insert_run(run(input)).unwrap());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let rows = usage_by_person_from(&usage.lock().unwrap(), &[], 0, i64::MAX).unwrap();
        let of = |p: Option<&str>| rows.iter().find(|r| r.person.as_deref() == p).cloned();
        let ana = of(Some("Ana")).expect("a row for the guest");
        let owner = of(None).expect("a row for the owner");
        assert_eq!(
            (ana.account_id.as_str(), ana.runs, ana.tokens),
            ("acc_claude_owner", 1, 910),
            "Ana's run, on the owner's plan"
        );
        assert_eq!(
            (owner.account_id.as_str(), owner.runs, owner.tokens),
            ("acc_claude_owner", 1, 110)
        );
        assert_eq!(rows.len(), 2);
    }
}
