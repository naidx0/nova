//! What each provider's last person-asked status check found, after T3 Code's provider snapshot (MIT, T3 Tools Inc.).
//! The book keeps rows only: nothing here schedules, scans or starts a check.

use crate::probe::ProbeResult;
use serde::Serialize;
use std::collections::BTreeMap;

/// One provider's row: its id and name, when it was checked, and what the check found.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub provider: String,
    pub name: String,
    pub checked_at: i64,
    #[serde(flatten)]
    pub result: ProbeResult,
}

/// The rows filed by person-asked checks.
#[derive(Debug, Clone, Default)]
pub struct Book {
    rows: BTreeMap<String, ProviderStatus>,
}

impl Book {
    /// The rows, by provider id.
    pub fn rows(&self) -> Vec<ProviderStatus> {
        self.rows.values().cloned().collect()
    }

    /// Takes one check of one provider, replacing only its row: every other row is left as it was.
    pub fn apply_one(
        &mut self,
        provider: String,
        name: String,
        result: ProbeResult,
        now_ms: i64,
    ) -> ProviderStatus {
        let row = ProviderStatus {
            provider: provider.clone(),
            name,
            checked_at: now_ms,
            result,
        };
        self.rows.insert(provider, row.clone());
        row
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::{Auth, AuthStatus, Status};
    use std::time::Duration;

    fn ready(label: &str) -> ProbeResult {
        ProbeResult {
            installed: true,
            version: Some("1.0.0".into()),
            status: Status::Ready,
            auth: Auth {
                status: AuthStatus::Authenticated,
                label: Some(label.into()),
                ..Auth::default()
            },
            message: None,
            usage_limits: None,
            models: Vec::new(),
        }
    }

    fn missing() -> ProbeResult {
        ProbeResult::not_installed("Grok")
    }

    /// A one-provider check replaces only that provider's row, and a person-asked failure is shown as found: there is
    /// no timer whose flaky answer a ready row has to survive.
    #[test]
    fn one_check_replaces_only_its_provider_and_shows_what_it_found() {
        let mut b = Book::default();
        b.apply_one("claude".into(), "Claude Code".into(), ready("Max plan"), 1);
        b.apply_one("grok".into(), "Grok".into(), missing(), 2);
        assert_eq!(b.rows().len(), 2);

        let failed = ProbeResult::failed(
            Some("1.0.0".into()),
            &crate::probe::ProbeError::Timeout(Duration::from_secs(10)),
        );
        let row = b.apply_one("claude".into(), "Claude Code".into(), failed, 3);
        assert_eq!(row.result.status, Status::Warning);
        let rows = b.rows();
        let claude = rows.iter().find(|r| r.provider == "claude").unwrap();
        let grok = rows.iter().find(|r| r.provider == "grok").unwrap();
        assert_eq!(
            (claude.result.status, claude.checked_at),
            (Status::Warning, 3)
        );
        assert_eq!((grok.result.installed, grok.checked_at), (false, 2));
    }
}
