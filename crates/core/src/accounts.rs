//! Every connected account per provider, as Settings > Providers lists them: name, plan, how it was connected, the
//! one default, and the narrower overrides the store holds (a project's, a workspace's or a Pilot's). Built from
//! seq-accounts' rows; no IO here.
use serde::{Deserialize, Serialize};

/// The variable a Claude key account's key travels in.
pub const ANTHROPIC_KEY_VAR: &str = "ANTHROPIC_API_KEY";
/// The variable a Claude endpoint account's key travels in.
pub const ANTHROPIC_TOKEN_VAR: &str = "ANTHROPIC_AUTH_TOKEN";
/// The variable a Gemini key account's key travels in.
pub const GEMINI_KEY_VAR: &str = "GEMINI_API_KEY";
/// The variable a Codex endpoint account's key travels in (named by `model_providers.cliproxyapi.env_key`).
pub const ENDPOINT_KEY_VAR: &str = "NOVA_PROXY_KEY";
/// The variable a Google connector's server gets the access token of Nova's own Google sign-in in
/// (`seq_accounts::oauth::google`, #1051): only that connector sets it, from the credential store.
pub const GOOGLE_TOKEN_VAR: &str = "GOOGLE_OAUTH_ACCESS_TOKEN";
/// Every variable seq-accounts puts an account's key in for a CLI, and the Google sign-in's token. Never printed, and
/// never handed on to a connector's server it was not kept for (`connectors::spawn_server`).
pub const SECRET_VARS: &[&str] = &[
    ANTHROPIC_TOKEN_VAR,
    ANTHROPIC_KEY_VAR,
    GEMINI_KEY_VAR,
    ENDPOINT_KEY_VAR,
    GOOGLE_TOKEN_VAR,
];

/// How an account was connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectedAs {
    /// The vendor CLI's own sign-in (its subscription).
    CliSignIn,
    /// A key the person pasted, kept in the OS credential store.
    ApiKey,
    /// A proxy the CLI is pointed at.
    Proxy,
}

impl ConnectedAs {
    pub fn words(self) -> &'static str {
        match self {
            ConnectedAs::CliSignIn => "CLI sign-in",
            ConnectedAs::ApiKey => "API key",
            ConnectedAs::Proxy => "Proxy",
        }
    }
}

/// Whether an account can run now, as the CLI's own status last reported it (seq-accounts keeps the last one; a key or
/// proxy account has no sign-in and is always ready). Never read from a login file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignIn {
    #[default]
    SignedIn,
    /// The login is stored but the CLI says it expired: sign in again.
    Expired,
    SignedOut,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountRow {
    pub id: String,
    pub provider: String,
    pub name: String,
    pub plan: Option<String>,
    /// The email or organisation the CLI's status last reported.
    pub identity: Option<String>,
    pub connected_as: ConnectedAs,
    pub is_default: bool,
    /// Milliseconds since the Unix epoch when the account was added; 0 for a row from an older Nova.
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub sign_in: SignIn,
}

impl AccountRow {
    /// The one state an account row shows (review 12: a row read "Signed in" and "Signed out" at once, the chip's
    /// fallback beside the sign-in word): "Expired" or "Signed out" when it cannot run, else its plan ("Max", "Claude
    /// Pro"), else how it is connected.
    pub fn state(&self) -> String {
        match self.sign_in {
            SignIn::Expired => "Expired".into(),
            SignIn::SignedOut => "Signed out".into(),
            SignIn::SignedIn => self
                .plan
                .clone()
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| {
                    match self.connected_as {
                        ConnectedAs::CliSignIn => "Signed in",
                        ConnectedAs::ApiKey => "API key",
                        ConnectedAs::Proxy => "Proxy",
                    }
                    .into()
                }),
        }
    }
}

/// A default narrower than `global`: `project:<id>`, `workspace:<id>` or `pilot:<id>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Override {
    pub scope: String,
    pub account_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderAccounts {
    pub provider: String,
    pub accounts: Vec<AccountRow>,
    pub overrides: Vec<Override>,
}

/// Groups `rows` by provider in first-added order. The default is the provider's `global` default when it names one of
/// its accounts, else its first-added account: the account a new chat runs on. `defaults` are (scope, provider, account).
pub fn by_provider(
    rows: Vec<AccountRow>,
    defaults: &[(String, String, String)],
) -> Vec<ProviderAccounts> {
    let mut out: Vec<ProviderAccounts> = vec![];
    for mut r in rows {
        r.is_default = false;
        match out.iter_mut().find(|p| p.provider == r.provider) {
            Some(p) => p.accounts.push(r),
            None => out.push(ProviderAccounts {
                provider: r.provider.clone(),
                accounts: vec![r],
                overrides: vec![],
            }),
        }
    }
    for p in &mut out {
        crate::sort::by_key(&mut p.accounts, |a| a.created_at);
    }
    crate::sort::by_key(&mut out, |p| {
        p.accounts.iter().map(|a| a.created_at).min().unwrap_or(0)
    });
    for p in &mut out {
        let chosen = defaults
            .iter()
            .find(|(s, prov, id)| {
                s == "global" && *prov == p.provider && p.accounts.iter().any(|a| a.id == *id)
            })
            .map(|d| d.2.clone())
            .unwrap_or_else(|| p.accounts[0].id.clone());
        for a in &mut p.accounts {
            a.is_default = a.id == chosen;
        }
        p.overrides = defaults
            .iter()
            .filter(|(s, prov, _)| s != "global" && *prov == p.provider)
            .map(|(s, _, id)| Override {
                scope: s.clone(),
                account_id: id.clone(),
            })
            .collect();
    }
    out
}

#[cfg(test)]
mod tests {
    /// Review 12: one state per account row, never "Signed in" and "Signed out" together.
    #[test]
    fn an_account_row_has_one_state() {
        let row = |sign_in, plan: Option<&str>| AccountRow {
            id: "a".into(),
            provider: "claude".into(),
            name: "Default".into(),
            plan: plan.map(String::from),
            identity: None,
            connected_as: ConnectedAs::CliSignIn,
            is_default: true,
            created_at: 1,
            sign_in,
        };
        assert_eq!(row(SignIn::SignedOut, None).state(), "Signed out");
        assert_eq!(row(SignIn::SignedOut, Some("Max")).state(), "Signed out");
        assert_eq!(row(SignIn::Expired, Some("Max")).state(), "Expired");
        assert_eq!(row(SignIn::SignedIn, Some("Max")).state(), "Max");
        assert_eq!(row(SignIn::SignedIn, None).state(), "Signed in");
    }

    use super::*;

    fn row(id: &str, provider: &str, how: ConnectedAs) -> AccountRow {
        AccountRow {
            id: id.into(),
            provider: provider.into(),
            name: id.into(),
            plan: None,
            identity: None,
            connected_as: how,
            is_default: false,
            created_at: 1,
            sign_in: SignIn::SignedIn,
        }
    }

    fn d(scope: &str, provider: &str, id: &str) -> (String, String, String) {
        (scope.into(), provider.into(), id.into())
    }

    #[test]
    fn every_account_lists_under_its_provider_with_exactly_one_default() {
        let rows = vec![
            row("c1", "claude", ConnectedAs::CliSignIn),
            row("c2", "claude", ConnectedAs::ApiKey),
            row("c3", "claude", ConnectedAs::Proxy),
            row("x1", "codex", ConnectedAs::CliSignIn),
        ];
        let defaults = [
            d("global", "claude", "c2"),
            d("project:p1", "claude", "c3"),
            d("pilot:researcher", "claude", "c1"),
            // A global default naming another provider's account never makes it this provider's default.
            d("global", "codex", "c1"),
        ];
        let got = by_provider(rows, &defaults);
        assert_eq!(
            got.iter().map(|p| p.provider.as_str()).collect::<Vec<_>>(),
            ["claude", "codex"]
        );
        let claude = &got[0];
        assert_eq!(claude.accounts.len(), 3);
        let on: Vec<&str> = claude
            .accounts
            .iter()
            .filter(|a| a.is_default)
            .map(|a| a.id.as_str())
            .collect();
        assert_eq!(on, ["c2"]);
        assert_eq!(
            claude.overrides,
            [
                Override {
                    scope: "project:p1".into(),
                    account_id: "c3".into()
                },
                Override {
                    scope: "pilot:researcher".into(),
                    account_id: "c1".into()
                },
            ]
        );
        // No usable global default: the first account is the default.
        assert!(got[1].accounts[0].is_default);
        assert!(got[1].overrides.is_empty());
        assert_eq!(
            [
                ConnectedAs::CliSignIn,
                ConnectedAs::ApiKey,
                ConnectedAs::Proxy
            ]
            .map(ConnectedAs::words),
            ["CLI sign-in", "API key", "Proxy"]
        );
        assert!(by_provider(vec![], &defaults).is_empty());
    }

    #[test]
    fn a_row_without_a_sign_in_reads_signed_in_and_each_state_round_trips() {
        let mut v = serde_json::to_value(row("c1", "claude", ConnectedAs::CliSignIn)).unwrap();
        v.as_object_mut().unwrap().remove("sign_in");
        let old: AccountRow = serde_json::from_value(v).unwrap();
        assert_eq!(old.sign_in, SignIn::SignedIn);
        for (s, word) in [
            (SignIn::SignedIn, "signed_in"),
            (SignIn::Expired, "expired"),
            (SignIn::SignedOut, "signed_out"),
        ] {
            assert_eq!(serde_json::to_value(s).unwrap(), word);
        }
    }
}
