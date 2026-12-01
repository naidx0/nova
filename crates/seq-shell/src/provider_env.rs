//! Settings, Providers, "Environment variables" (T3 Code's per-provider Variables): names and plain values on this
//! device's store, a secret's value in the OS credential store (seq-vault, the connectors' `Secrets`), never in a file,
//! the settings or a log. Every session a provider starts gets them in its environment (`Live::open_with`), after the
//! account's own, which they never replace.
use sequence_core::connectors::Secrets;
use sequence_core::Store;
use serde::{Deserialize, Serialize};

/// The most variables a provider keeps, the longest name and the longest value.
pub const VARS_MAX: usize = 24;
pub const NAME_MAX: usize = 64;
pub const VALUE_MAX: usize = 4096;

/// Names Sequence sets or relies on itself: the account's home folders, the harness's own variables, PATH and HOME.
const RESERVED: [&str; 7] = [
    "PATH",
    "HOME",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "GEMINI_CLI_HOME",
    "GROK_HOME",
    "CLAUDE_CODE_ENTRYPOINT",
];

/// Words that make a variable a secret: its value goes to the credential store and is never shown again.
const SECRET_WORDS: [&str; 6] = ["KEY", "TOKEN", "SECRET", "PASSWORD", "CREDENTIAL", "AUTH"];

/// One variable as the page lists it: a secret's value is never returned.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Var {
    pub name: String,
    pub secret: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

fn key(kind: &str) -> String {
    format!("provider_env.{kind}")
}

/// The credential store's id for provider `kind`'s secret variables.
pub fn vault_id(kind: &str) -> String {
    format!("provider-env-{kind}")
}

/// Whether `name` can be set: 1 to [`NAME_MAX`] of `A-Z`, `0-9` and `_`, not starting with a digit, and not one
/// Sequence sets itself ([`RESERVED`], or any `SEQ_` name).
pub fn valid_name(name: &str) -> bool {
    (1..=NAME_MAX).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_uppercase() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        && !RESERVED.contains(&name)
        && !name.starts_with("SEQ_")
}

/// Whether `name` is always a secret (its name holds KEY, TOKEN, SECRET, PASSWORD, CREDENTIAL or AUTH). Any other
/// name is a secret when the person marks it one (the row's Secret switch, T3 Code's "sensitive").
pub fn is_secret(name: &str) -> bool {
    SECRET_WORDS.iter().any(|w| name.contains(w))
}

/// Provider `kind`'s variables, oldest first. A secret's value stays in the credential store.
pub fn list(store: &Store, kind: &str) -> Vec<Var> {
    store
        .kv(&key(kind))
        .ok()
        .flatten()
        .and_then(|t| serde_json::from_str::<Vec<Var>>(&t).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|v| valid_name(&v.name))
        .map(|v| Var {
            value: if v.secret { None } else { v.value },
            ..v
        })
        .collect()
}

/// Sets provider `kind`'s variable `name` to `value`, or removes it (`None`). It is a secret when `secret` is set or
/// [`is_secret`] says so: its value goes to `vault` and the store keeps its name only. A secret set plain again (a new
/// value, `secret` off, a name [`is_secret`] does not hold) leaves the vault. Refused, saving nothing: a name
/// [`valid_name`] refuses, a value over [`VALUE_MAX`] or with a line break or NUL, or more than [`VARS_MAX`] variables.
pub fn set(
    store: &Store,
    vault: &dyn Secrets,
    kind: &str,
    name: &str,
    value: Option<&str>,
    secret: bool,
) -> Result<(), String> {
    if !valid_name(name) {
        return Err(format!(
            "{name} is not a name Sequence can set: use A-Z, 0-9 and _, and not one Sequence sets itself."
        ));
    }
    let mut vars = list(store, kind);
    let at = vars.iter().position(|v| v.name == name);
    let was_secret = at.is_some_and(|i| vars[i].secret);
    let secret = secret || is_secret(name);
    let Some(value) = value else {
        if let Some(i) = at {
            vars.remove(i);
        }
        if was_secret || is_secret(name) {
            vault.delete(&vault_id(kind), name)?;
        }
        return save(store, kind, &vars);
    };
    if value.len() > VALUE_MAX || value.chars().any(|c| c == '\0' || c == '\n' || c == '\r') {
        return Err(format!("{name}'s value is too long or holds a line break."));
    }
    if at.is_none() && vars.len() >= VARS_MAX {
        return Err(format!("At most {VARS_MAX} variables."));
    }
    if secret {
        vault.put(&vault_id(kind), name, value)?;
    } else if was_secret {
        vault.delete(&vault_id(kind), name)?;
    }
    let var = Var {
        name: name.to_string(),
        secret,
        value: (!secret).then(|| value.to_string()),
    };
    match at {
        Some(i) => vars[i] = var,
        None => vars.push(var),
    }
    save(store, kind, &vars)
}

/// Marks provider `kind`'s plain variable `name` a secret: its value moves to `vault` and leaves the store. A secret
/// stays one; turning it plain takes a new value ([`set`]), so a secret's value never comes back out.
pub fn secure(store: &Store, vault: &dyn Secrets, kind: &str, name: &str) -> Result<(), String> {
    let Some(v) = list(store, kind).into_iter().find(|v| v.name == name) else {
        return Err(format!("There is no variable called {name}."));
    };
    if v.secret {
        return Ok(());
    }
    set(
        store,
        vault,
        kind,
        name,
        Some(v.value.as_deref().unwrap_or_default()),
        true,
    )
}

fn save(store: &Store, kind: &str, vars: &[Var]) -> Result<(), String> {
    if vars.is_empty() {
        return store.delete_kv(&key(kind)).map_err(|e| e.to_string());
    }
    let text = serde_json::to_string(vars).map_err(|e| e.to_string())?;
    store.set_kv(&key(kind), &text).map_err(|e| e.to_string())
}

/// Provider `kind`'s variables with their values, a secret's read from `vault`: what a session it starts gets. A
/// secret the store cannot give is left out.
pub fn env_for(store: &Store, vault: &dyn Secrets, kind: &str) -> Vec<(String, String)> {
    list(store, kind)
        .into_iter()
        .filter_map(|v| {
            let value = if v.secret {
                vault.get(&vault_id(kind), &v.name).ok().flatten()?
            } else {
                v.value?
            };
            Some((v.name, value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::connectors::MemSecrets;

    /// A plain variable is kept with its value; a secret's value goes to the credential store only, so the store's
    /// text never holds it and the list never returns it; both reach the session's environment; removing a secret
    /// deletes it from the credential store too.
    #[test]
    fn a_secret_value_lives_only_in_the_credential_store() {
        let store = Store::memory_db().unwrap();
        let vault = MemSecrets::default();
        set(
            &store,
            &vault,
            "codex",
            "OPENAI_BASE_URL",
            Some("https://proxy.example/v1"),
            false,
        )
        .unwrap();
        set(
            &store,
            &vault,
            "codex",
            "OPENAI_API_KEY",
            Some("sk-planted-secret"),
            false,
        )
        .unwrap();
        let text = store.kv(&key("codex")).unwrap().unwrap();
        assert!(!text.contains("sk-planted-secret"), "{text}");
        let listed = list(&store, "codex");
        assert_eq!(listed.len(), 2);
        assert_eq!(
            listed[1],
            Var {
                name: "OPENAI_API_KEY".into(),
                secret: true,
                value: None
            }
        );
        assert_eq!(listed[0].value.as_deref(), Some("https://proxy.example/v1"));
        assert_eq!(
            env_for(&store, &vault, "codex"),
            vec![
                (
                    "OPENAI_BASE_URL".to_string(),
                    "https://proxy.example/v1".to_string()
                ),
                (
                    "OPENAI_API_KEY".to_string(),
                    "sk-planted-secret".to_string()
                )
            ]
        );
        assert!(
            env_for(&store, &vault, "claude").is_empty(),
            "one provider's variables are its own"
        );
        set(&store, &vault, "codex", "OPENAI_API_KEY", None, false).unwrap();
        assert_eq!(
            vault.get(&vault_id("codex"), "OPENAI_API_KEY").unwrap(),
            None
        );
        assert_eq!(list(&store, "codex").len(), 1);
    }

    /// A name no word marks is a secret when the person marks it one: set as a secret, or a plain one secured later,
    /// its value is in the credential store only, never the store's text or the list; it still reaches the session.
    /// A secret goes plain again only with a new value, which leaves the credential store. A name a word marks stays
    /// a secret whatever the switch says.
    #[test]
    fn a_name_marked_secret_never_reaches_the_store() {
        let store = Store::memory_db().unwrap();
        let vault = MemSecrets::default();
        set(
            &store,
            &vault,
            "codex",
            "OPENAI_PAT",
            Some("pat-planted"),
            true,
        )
        .unwrap();
        set(
            &store,
            &vault,
            "codex",
            "GH_PASS",
            Some("pass-planted"),
            false,
        )
        .unwrap();
        secure(&store, &vault, "codex", "GH_PASS").unwrap();
        let text = store.kv(&key("codex")).unwrap().unwrap();
        assert!(
            !text.contains("pat-planted") && !text.contains("pass-planted"),
            "{text}"
        );
        assert!(list(&store, "codex")
            .iter()
            .all(|v| v.secret && v.value.is_none()));
        assert_eq!(
            env_for(&store, &vault, "codex"),
            vec![
                ("OPENAI_PAT".to_string(), "pat-planted".to_string()),
                ("GH_PASS".to_string(), "pass-planted".to_string())
            ]
        );
        set(&store, &vault, "codex", "GH_PASS", Some("plain-now"), false).unwrap();
        assert_eq!(vault.get(&vault_id("codex"), "GH_PASS").unwrap(), None);
        assert_eq!(list(&store, "codex")[1].value.as_deref(), Some("plain-now"));
        set(
            &store,
            &vault,
            "codex",
            "OPENAI_API_KEY",
            Some("sk-x"),
            false,
        )
        .unwrap();
        assert!(
            list(&store, "codex")[2].secret,
            "a KEY name is always a secret"
        );
        set(&store, &vault, "codex", "OPENAI_PAT", None, false).unwrap();
        assert_eq!(vault.get(&vault_id("codex"), "OPENAI_PAT").unwrap(), None);
        assert!(secure(&store, &vault, "codex", "NOPE").is_err());
    }

    #[test]
    fn names_sequence_sets_itself_and_bad_values_are_refused() {
        let store = Store::memory_db().unwrap();
        let vault = MemSecrets::default();
        for bad in [
            "PATH",
            "HOME",
            "CODEX_HOME",
            "SEQ_RUN_TOKEN",
            "lower",
            "1X",
            "A-B",
            "",
        ] {
            assert!(
                set(&store, &vault, "codex", bad, Some("x"), false).is_err(),
                "{bad:?}"
            );
        }
        assert!(set(&store, &vault, "codex", "X", Some("a\nb"), false).is_err());
        assert!(set(
            &store,
            &vault,
            "codex",
            "X",
            Some(&"v".repeat(VALUE_MAX + 1)),
            false
        )
        .is_err());
        for i in 0..VARS_MAX {
            set(&store, &vault, "codex", &format!("V{i}"), Some("1"), false).unwrap();
        }
        assert!(set(&store, &vault, "codex", "ONE_MORE", Some("1"), false).is_err());
        assert!(
            set(&store, &vault, "codex", "V0", Some("2"), false).is_ok(),
            "changing one is not adding one"
        );
        assert!(list(&store, "codex").iter().all(|v| !v.secret));
    }
}
