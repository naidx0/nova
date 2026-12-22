//! The AI tools a person can run work with, for a first start: which are on this computer, how each is signed in to and
//! installed, and adding the ones they pick. Whether one is signed in is its own check (`provider_status_check_one`).
use crate::views;
use seq_shell::{e, providers, Api, R};
use sequence_core::providers::{registry, shown};
use serde_json::{json, Value};

/// Shown even when neither is here, for a person who has no tool yet.
const FIRST: [&str; 2] = ["claude", "codex"];

/// The vendor's own command (code.claude.com/docs/en/setup). It is only shown: the person runs it.
fn install_command(provider: &str) -> Option<&'static str> {
    (provider == "claude").then_some(if cfg!(windows) {
        "irm https://claude.ai/install.ps1 | iex"
    } else {
        "curl -fsSL https://claude.ai/install.sh | bash"
    })
}

fn sign_in(provider: &str) -> &'static str {
    if providers::login_args(provider).is_some() {
        "here"
    } else if providers::code_login_args(provider).is_some() {
        "code"
    } else {
        "terminal"
    }
}

/// `again`: the person installed something, so where programs are found is read again first.
pub fn list(api: &Api, again: bool) -> R<Value> {
    if again {
        seq_clis::refresh_path_from_login_shell();
    }
    let found = api.installed_ids();
    let rows = &registry().providers;
    let first = |id: &str| FIRST.iter().position(|f| *f == id);
    let mut rows: Vec<_> = (rows.iter())
        .filter(|p| shown(&p.id) && providers::chat_runnable(&p.id))
        .filter(|p| found.contains(&p.id) || first(&p.id).is_some())
        .collect();
    rows.sort_by_key(|p| first(&p.id).unwrap_or(FIRST.len()));
    let added = views::refresh_providers(api, None)?;
    let row = |p: &&sequence_core::providers::Provider| {
        json!({
            "provider": p.id, "name": p.name, "installed": found.contains(&p.id),
            "added": added.contains(&p.id), "sign_in": sign_in(&p.id),
            "managed": seq_shell::provider_install::supported(&p.id),
            "command": install_command(&p.id),
        })
    };
    Ok(rows.iter().map(row).collect())
}

/// The person's yes to run work with these. One with no account yet takes the sign-in its CLI already has here; one the
/// person took away before comes back.
pub fn add(api: &Api, picked: &[String]) -> R<Value> {
    let found = api.installed_ids();
    if let Some(missing) = picked.iter().find(|id| !found.contains(id)) {
        return Err(format!("{missing} is not installed on this computer"));
    }
    let accounts = api.accounts_list()?;
    for id in picked {
        if !(accounts.iter()).any(|a| a.provider == *id && !a.accounts.is_empty()) {
            // A tool with no sign-in Nova can see still runs on its own.
            let _ = api.accounts_adopt_login(id);
        }
    }
    let prefs = views::settings(api, None)?;
    let ids = |key: &str| -> R<Vec<String>> {
        let list = prefs.get(key).filter(|v| !v.is_null()).cloned();
        list.map_or(Ok(Vec::new()), |v| serde_json::from_value(v).map_err(e))
    };
    let (mut added, mut hidden) = (ids("added")?, ids("hidden")?);
    hidden.retain(|h| !picked.iter().any(|id| *h == format!("removed:{id}")));
    added.extend(
        picked
            .iter()
            .filter(|id| !added.contains(id))
            .cloned()
            .collect::<Vec<_>>(),
    );
    views::settings(api, Some(&json!({"added":added,"hidden":hidden})))
}
