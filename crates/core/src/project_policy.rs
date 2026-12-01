//! A folder's own run policy: the ceiling every run in the folder keeps to and the calls it always
//! asks before — the project scope under the workspace's admin policy ([`crate::workspace_policy`]),
//! which still caps above it. The record is the artifact a project gets when its folder is added,
//! where `AGENTS.md` and `rules.md` are only advisory markdown; the folder's gate commands already
//! live in the gates store beside it.
//!
//! The record is stored against the folder's `project_key`, so a `\\?\` or trailing-slash spelling
//! of the folder finds the same policy, and a folder with no record restricts nothing. Enforcement
//! is the run path's: it pins `highest_mode` as a run ceiling and each `ask_before` word as a hold
//! ([`crate::approval::ApprovalHub::set_run_ceiling`], [`set_run_pilot`](crate::approval::ApprovalHub::set_run_pilot))
//! the way a Pilot's own words and the person's guardrails hold, added to both.
use crate::approval::Mode;
use crate::store::{now, project_key, Store};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

/// The policy one folder's runs keep to (the `project_policies` table: one JSON row per folder key).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectPolicy {
    /// The highest mode a run in the folder may reach: a Skip run under an Ask ceiling still asks.
    pub highest_mode: Mode,
    /// The calls the folder always asks before — words of the guardrails' vocabulary
    /// ([`crate::pilots::GUARDRAIL_WORDS`]: email, spend, delete, publish) — held in every mode.
    #[serde(default)]
    pub ask_before: Vec<String>,
}

impl Default for ProjectPolicy {
    /// No restriction: a record that caps nothing reads the same as no record.
    fn default() -> Self {
        ProjectPolicy {
            highest_mode: Mode::Skip,
            ask_before: vec![],
        }
    }
}

impl Store {
    /// The folder's own policy; `None` when none was ever set. The folder is read as its
    /// [`project_key`], the key `threads.project` rows and the gates' records use, so any spelling
    /// of the folder finds the record.
    pub fn project_policy(&self, folder: &str) -> Result<Option<ProjectPolicy>, String> {
        let row: Option<String> = self
            .conn
            .query_row(
                "SELECT policy FROM project_policies WHERE folder=?1",
                [project_key(folder.trim())],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        row.map(|p| crate::json_from_str(&p).map_err(|e| e.to_string()))
            .transpose()
    }

    /// Set the folder's policy; the stored record comes back. Every `ask_before` word is one of the
    /// guardrails' vocabulary, and an empty folder holds no record.
    pub fn set_project_policy(
        &self,
        folder: &str,
        policy: &ProjectPolicy,
    ) -> Result<ProjectPolicy, String> {
        if let Some(w) = policy
            .ask_before
            .iter()
            .find(|w| !crate::pilots::GUARDRAIL_WORDS.contains(&w.as_str()))
        {
            return Err(format!(
                "{w}: ask before takes email, spend, delete, publish or install."
            ));
        }
        let key = project_key(folder.trim());
        if key.is_empty() {
            return Err("A project policy needs a folder.".into());
        }
        let json = crate::json_to_string(policy).map_err(|e| e.to_string())?;
        self.conn
            .execute(
                "INSERT INTO project_policies(folder,policy,updated_at) VALUES(?1,?2,?3)
                 ON CONFLICT(folder) DO UPDATE SET policy=excluded.policy, updated_at=excluded.updated_at",
                rusqlite::params![key, json, now()],
            )
            .map_err(|e| e.to_string())?;
        Ok(self.project_policy(folder)?.expect("just written"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> ProjectPolicy {
        ProjectPolicy {
            highest_mode: Mode::Ask,
            ask_before: vec!["publish".into(), "delete".into()],
        }
    }

    #[test]
    fn a_folder_keeps_one_policy_under_every_spelling() {
        let s = Store::memory_db().unwrap();
        let p = policy();
        s.set_project_policy(r"C:\src\app\", &p).unwrap();
        for spelling in ["C:\\src\\app\\", "C:/src/app", r"\\?\C:\src\app"] {
            assert_eq!(
                s.project_policy(spelling).unwrap().as_ref(),
                Some(&p),
                "{spelling}"
            );
        }
        // Another folder, even one differing only by case off Windows, holds nothing.
        for other in ["D:/src/app", ""] {
            assert_eq!(s.project_policy(other).unwrap(), None, "{other}");
        }
        // A case-only spelling is the folder on Windows and another one elsewhere.
        assert_eq!(
            s.project_policy("c:/src/app").unwrap().is_some(),
            cfg!(windows)
        );
    }

    #[test]
    fn bad_words_and_an_empty_folder_are_refused() {
        let s = Store::memory_db().unwrap();
        let mut p = policy();
        p.ask_before.push("fly".into());
        let e = s.set_project_policy("C:/src/app", &p).unwrap_err();
        assert!(e.contains("fly"), "{e}");
        let e = s
            .set_project_policy("  ", &ProjectPolicy::default())
            .unwrap_err();
        assert!(e.contains("folder"), "{e}");
        // Nothing refused wrote a record.
        assert_eq!(s.project_policy("C:/src/app").unwrap(), None);
    }

    #[test]
    fn an_unset_or_default_policy_restricts_nothing() {
        let s = Store::memory_db().unwrap();
        assert_eq!(s.project_policy("C:/x").unwrap(), None);
        s.set_project_policy("C:/x", &ProjectPolicy::default())
            .unwrap();
        assert_eq!(
            s.project_policy("C:/x").unwrap(),
            Some(ProjectPolicy::default())
        );
    }
}
