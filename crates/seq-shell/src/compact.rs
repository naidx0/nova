//! Where a thread's CLI compacts its session by itself, from the CLI's own settings. Read only: nothing here writes a
//! CLI's file, and none of these files holds a sign-in. Claude Code takes its settings from the `env` of its
//! settings.json (the folder's `.claude/settings.local.json`, then `.claude/settings.json`, then its home's), which it
//! lays over the environment it starts with; Codex takes its limit from its home's config.toml.
use std::path::Path;

/// The person's setting `key` for `provider`'s CLI with its config in `home`, working in `folder`; `env` is the
/// environment the CLI starts with.
fn setting(
    provider: &str,
    key: &str,
    home: &Path,
    folder: Option<&Path>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    match provider {
        "claude" => {
            let project = |name: &str| folder.map(|f| f.join(".claude").join(name));
            [
                project("settings.local.json"),
                project("settings.json"),
                Some(home.join("settings.json")),
            ]
            .into_iter()
            .flatten()
            .find_map(|file| {
                let v: serde_json::Value =
                    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
                match &v["env"][key] {
                    serde_json::Value::String(s) => Some(s.clone()),
                    serde_json::Value::Number(n) => Some(n.to_string()),
                    _ => None,
                }
            })
            .or_else(|| env(key))
        }
        "codex" => {
            let text = std::fs::read_to_string(home.join("config.toml")).ok()?;
            let table: toml::Table = text.parse().ok()?;
            table.get(key)?.as_integer().map(|n| n.to_string())
        }
        _ => None,
    }
}

/// The tokens at which `provider`'s CLI compacts by itself in a `window` it reported
/// ([`seq_providers::compact_at`]), with the person's own settings read from `home`, `folder` and `env`.
pub fn at(
    provider: &str,
    window: u64,
    home: &Path,
    folder: Option<&Path>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Option<u64> {
    seq_providers::compact_at(provider, window, &|key| {
        setting(provider, key, home, folder, env)
    })
}

#[cfg(test)]
mod tests {
    use super::at;
    use seq_providers::{CLAUDE_COMPACT_PCT, CODEX_COMPACT_LIMIT};
    use std::path::PathBuf;

    /// An empty folder of this test's own.
    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("seq-compact-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// Claude Code's share comes from its own settings: the home's settings.json, the folder's over it, the folder's
    /// local one over both, and each of them over the environment the CLI starts with. Control: with nothing set
    /// anywhere, the CLI's default.
    #[test]
    fn claude_codes_point_is_read_from_its_own_settings() {
        let (home, folder) = (dir("claude-home"), dir("claude-folder"));
        let none = |_: &str| None;
        let env = |key: &str| (key == CLAUDE_COMPACT_PCT).then(|| "40".to_string());
        let read =
            |env: &dyn Fn(&str) -> Option<String>| at("claude", 200_000, &home, Some(&folder), env);
        assert_eq!(read(&none), Some(167_000), "control: nothing set");
        assert_eq!(read(&env), Some(80_000), "the environment it starts with");
        write(
            home.join("settings.json"),
            r#"{"model":"opus","env":{"CLAUDE_AUTOCOMPACT_PCT_OVERRIDE":"50"}}"#,
        );
        assert_eq!(
            read(&env),
            Some(100_000),
            "its home's settings.json, over the environment"
        );
        write(
            folder.join(".claude/settings.json"),
            r#"{"env":{"CLAUDE_AUTOCOMPACT_PCT_OVERRIDE":60}}"#,
        );
        assert_eq!(
            read(&none),
            Some(120_000),
            "the folder's settings.json, a number as well as a string"
        );
        write(
            folder.join(".claude/settings.local.json"),
            r#"{"env":{"CLAUDE_AUTOCOMPACT_PCT_OVERRIDE":"70"}}"#,
        );
        assert_eq!(read(&none), Some(140_000), "the folder's local settings");
        assert_eq!(
            at("claude", 200_000, &home, None, &none),
            Some(100_000),
            "no folder: the home's alone"
        );
        write(home.join("settings.json"), "{ not json");
        assert_eq!(
            at("claude", 200_000, &home, None, &none),
            Some(167_000),
            "a file that does not read is nothing set"
        );
        for d in [home, folder] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// Codex's limit comes from the top of its home's config.toml, never from a table under it. Control: no file, its
    /// default.
    #[test]
    fn codexs_limit_is_read_from_its_config() {
        let home = dir("codex-home");
        let none = |_: &str| None;
        let read = || at("codex", 272_000, &home, None, &none);
        assert_eq!(read(), Some(244_800), "control: no config.toml");
        write(
            home.join("config.toml"),
            "model = \"gpt-5.5\"\nmodel_auto_compact_token_limit = 180000\n\n[features]\nweb = true\n",
        );
        assert_eq!(read(), Some(180_000), "its own limit");
        write(
            home.join("config.toml"),
            "model = \"gpt-5.5\"\n\n[profiles.fast]\nmodel_auto_compact_token_limit = 90000\n",
        );
        assert_eq!(
            read(),
            Some(244_800),
            "a profile's limit is not the top one"
        );
        assert_eq!(
            at("codex", 272_000, &home, None, &|key: &str| {
                (key == CODEX_COMPACT_LIMIT).then(|| "1000".to_string())
            }),
            Some(244_800),
            "Codex reads no environment for it"
        );
        let _ = std::fs::remove_dir_all(home);
    }
}
