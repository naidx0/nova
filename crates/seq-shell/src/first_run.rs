//! First run's back end (review 12 section 1, amendment 4: a Nova chat in the real app, one question at a time). The
//! plans question shows what is on this computer, already picked ("Found on this computer"); the sign-in question runs
//! the CLI's own login (`Api::accounts_connect`, ToS rule 4: nothing here reads or copies a token); the folder question
//! shows the default workspace (`nova_data::default_folder_path`); the run is shown once (`first-run.json`), and
//! "Run setup again" clears it.
use crate::{e, Api, R};
use serde::Serialize;

/// One provider the plans question offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FoundProvider {
    /// The provider id (`claude`, `codex`).
    pub provider: String,
    /// Its name as the app shows it ("Claude Code").
    pub name: String,
    /// Found on this computer: its CLI's default home, or an account Nova holds. Such a tile arrives picked.
    pub found: bool,
    /// Signed in: a saved login in its default home, or an account Nova holds.
    pub signed_in: bool,
    /// The plan of its account, when one is known ("Max").
    pub plan: Option<String>,
}

/// What the first run asks from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FirstRun {
    /// Every provider a person may pick (never a hidden one), the found ones first, each group in registry order.
    pub providers: Vec<FoundProvider>,
    /// The first run was finished or skipped on this data folder.
    pub done: bool,
}

const DONE_FILE: &str = "first-run.json";

/// [`FirstRun`] from what detection found, the accounts Nova holds, and the data folder.
pub fn first_run_from(
    data: &std::path::Path,
    found: &[seq_accounts::DetectFound],
    accounts: &[seq_accounts::Account],
) -> FirstRun {
    let mut providers: Vec<FoundProvider> = sequence_core::detect::KNOWN
        .iter()
        .filter(|(id, _, _)| {
            seq_accounts::PROVIDERS.contains(id) && sequence_core::providers::shown(id)
        })
        .map(|(id, name, _)| {
            let held: Vec<&seq_accounts::Account> =
                accounts.iter().filter(|a| a.provider == *id).collect();
            let home = found.iter().find(|f| f.provider == *id);
            FoundProvider {
                provider: id.to_string(),
                name: name.to_string(),
                found: home.is_some() || !held.is_empty(),
                signed_in: home.is_some_and(|f| f.has_login) || !held.is_empty(),
                plan: held.iter().find_map(|a| a.plan.clone()),
            }
        })
        .collect();
    // The found first; inside each group by name, so no provider leads because the registry lists it first.
    providers.sort_by_key(|p| (!p.found, p.name.to_lowercase()));
    FirstRun {
        providers,
        done: data.join(DONE_FILE).exists(),
    }
}

/// Marks the first run of `data` done (`true`) or to be shown again (`false`).
pub fn set_done(data: &std::path::Path, done: bool) -> R<()> {
    let path = data.join(DONE_FILE);
    if done {
        let at = jiff::Timestamp::now().as_millisecond();
        std::fs::write(&path, serde_json::json!({ "done_at": at }).to_string()).map_err(e)
    } else {
        match std::fs::remove_file(&path) {
            Err(x) if x.kind() != std::io::ErrorKind::NotFound => Err(e(x)),
            _ => Ok(()),
        }
    }
}

impl Api {
    /// What the first run asks from: the providers with the ones Nova holds accounts for (no scan), and whether it ran.
    pub fn first_run(&self) -> R<FirstRun> {
        let db = crate::accounts::db(self)?;
        let data = self.first_run_data();
        Ok(first_run_from(&data, &[], &db.list().map_err(e)?))
    }

    /// The first run is finished or skipped (`true`), or "Run setup again" opens it next (`false`).
    pub fn first_run_set_done(&self, done: bool) -> R<()> {
        set_done(&self.first_run_data(), done)
    }

    fn first_run_data(&self) -> std::path::PathBuf {
        match self.live.get() {
            Some(l) => l.data.clone(),
            None => crate::live::data_dir(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review 12 section 1: what is found on this computer arrives picked, a hidden provider is never offered, the plan
    /// shows when an account knows it, and the run is shown once until "Run setup again".
    #[test]
    fn what_is_found_on_this_computer_arrives_picked_and_the_run_is_shown_once() {
        let dir = tempfile::tempdir().unwrap();
        let (data, home) = (dir.path().join("data"), dir.path().join("home"));
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        std::fs::write(home.join(".codex/auth.json"), "opaque fixture").unwrap();
        std::fs::create_dir_all(home.join(".gemini")).unwrap();
        let accounts = seq_accounts::Accounts::open(data.clone(), home.clone())
            .unwrap()
            .with_store(Box::new(seq_vault::MemStore::default()));
        accounts.add("claude", "Work", None, false).unwrap();
        let run = first_run_from(&data, &accounts.detect().found, &accounts.list().unwrap());
        let found: Vec<&str> = run
            .providers
            .iter()
            .filter(|p| p.found)
            .map(|p| p.provider.as_str())
            .collect();
        assert_eq!(found, ["claude", "codex"], "found first, by name: {run:?}");
        assert!(
            run.providers.iter().take(2).all(|p| p.signed_in),
            "an account, a saved login"
        );
        assert!(
            run.providers.iter().skip(2).all(|p| !p.found),
            "the rest are offered, not picked"
        );
        // Walk r2 K10 and finding 9: the offered rest favours no provider; it reads in name order, not the registry's
        // (which lists Claude Code first).
        let rest: Vec<String> = run
            .providers
            .iter()
            .skip(2)
            .map(|p| p.name.to_lowercase())
            .collect();
        let mut sorted = rest.clone();
        sorted.sort();
        assert_eq!(rest, sorted, "the rest in name order");
        let none = first_run_from(&data, &[], &[]);
        assert_ne!(
            none.providers.first().map(|p| p.provider.as_str()),
            Some("claude"),
            "nothing found: Claude Code does not lead"
        );
        assert!(
            !run.providers.iter().any(|p| p.provider == "gemini"),
            "Gemini CLI is hidden"
        );
        assert!(
            run.providers.iter().any(|p| p.provider == "antigravity"),
            "Antigravity is Google"
        );
        assert!(!run.done);
        set_done(&data, true).unwrap();
        assert!(first_run_from(&data, &[], &[]).done, "shown once");
        set_done(&data, false).unwrap();
        set_done(&data, false).unwrap();
        assert!(
            !first_run_from(&data, &[], &[]).done,
            "Run setup again opens it"
        );
    }
}
