//! The receipt under a run (T3 Code): `Api::run_receipt` sums the thread's run log.
use crate::{Api, R};
use sequence_core::receipt::{self, Receipt};
use sequence_core::runlog::RunLog;

impl Api {
    /// The receipt of `thread_id`'s run log: tool calls by name, connector calls by scope, provider
    /// switches, the files write steps named. A thread with no log receipts empty; a store that
    /// keeps none (in memory) errors.
    pub fn run_receipt(&self, thread_id: i64) -> R<Receipt> {
        let (root, rows) = {
            let s = self.store.lock().unwrap();
            let root = s.runlog_root().map(|r| r.to_path_buf());
            (root, s.connectors().unwrap_or_default())
        };
        let root = root.ok_or_else(|| "run log unavailable".to_string())?;
        let records = RunLog::at(root)
            .read(thread_id, 1, None)
            .map_err(crate::e)?;
        Ok(receipt::from_run(&records, &rows))
    }
}

/// `src` naming a git repository rather than a plugin folder: an `https://`/`http://`/`git@`/`ssh://` URL, or a
/// path ending `.git` (a local repo — how tests fetch without a network).
fn is_git_source(src: &str) -> bool {
    ["https://", "http://", "ssh://", "git@"]
        .iter()
        .any(|p| src.starts_with(p))
        || src.ends_with(".git")
}

/// A git source may name one subdirectory of the cloned repo as the plugin folder, `:` after the `.git`:
/// `https://github.com/x/plugins.git:plugins/example`. The `:` only splits when what precedes it ends in
/// `.git`, so a port (`https://host:8443/x`) or a scp-style `git@host:x/y.git` still reads as one source.
/// The subdir is a plain relative path; anything else fails closed.
fn split_subdir(src: &str) -> R<(&str, Option<&str>)> {
    let Some((base, sub)) = src.rsplit_once(':') else {
        return Ok((src, None));
    };
    if !base.ends_with(".git") {
        return Ok((src, None));
    }
    let bad = sub.is_empty()
        || sub.starts_with('/')
        || sub.contains('\\')
        || sub
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..");
    if bad {
        return Err(format!("bad plugin subdir after .git: {sub}"));
    }
    Ok((base, Some(sub)))
}

/// Clone `url` into a throwaway folder; the clone is never run, only read through the same sha256-checked path a
/// folder takes. The folder must outlive the install: staging reads from it.
fn clone_git(url: &str) -> R<tempfile::TempDir> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut c = std::process::Command::new("git");
    // Byte for byte: Git for Windows' default `core.autocrlf=true` writes CRLF, and every file then fails its sha256.
    c.args([
        "-c",
        "core.autocrlf=false",
        "clone",
        "--depth",
        "1",
        "--quiet",
        "--",
    ])
    .arg(url)
    .arg(dir.path());
    sequence_core::process::hide_console(&mut c);
    let out = c.output().map_err(|e| format!("git did not run: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "the clone did not complete: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(dir)
}

/// The folder `src` reads as: `src` itself when it names a folder on disk, or a clone of it when it names a
/// git repository or a `catalog` id (the entry's `url` resolves by the same rule). A git source may add
/// `:<subdir>` after the `.git` to pick one folder of the clone ([`split_subdir`]). The clone is held for as
/// long as the caller needs to read from it; a `src` that is none of these is refused by name.
fn plugin_folder(
    src: &str,
    catalog: &[crate::catalog::Entry<'_>],
) -> R<(Option<tempfile::TempDir>, std::path::PathBuf)> {
    // A catalog id wins over a same-named folder under the working directory: a picked entry never reads a stray folder.
    let src = src.trim();
    if src.is_empty() {
        return Err("no plugin given: a folder, a git URL or a catalog id".into());
    }
    if let Some(e) = catalog.iter().find(|e| e.id == src) {
        return plugin_folder(e.url, &[]);
    }
    let (base, sub) = split_subdir(src)?;
    if is_git_source(base) {
        let tmp = clone_git(base)?;
        let mut path = tmp.path().to_path_buf();
        if let Some(sub) = sub {
            path = path.join(sub);
            if !path.join("plugin.json").is_file() {
                return Err(format!("the clone's subdir {sub} has no plugin.json"));
            }
        }
        Ok((Some(tmp), path))
    } else if std::path::Path::new(src).exists() {
        Ok((None, std::path::PathBuf::from(src)))
    } else {
        Err(format!(
            "no plugin named {src}: not a folder, a git URL or a catalog id"
        ))
    }
}

impl Api {
    /// What the plugin at `dir` will do, read before install: its tools, the scope each will run
    /// with (`write` when the manifest names none) and the secrets it asks for. `dir` is a folder, a git URL
    /// (cloned and checked the same way) or the id of a [`Api::plugin_catalog`] entry, which resolves to the
    /// entry's source first; an id the catalog does not have is refused by name. Installs nothing; a source
    /// that would not install (bad manifest, a file that does not match its hash) errors.
    pub fn plugin_preview(&self, dir: String) -> R<seq_mcp::plugins::Preview> {
        let (_keep, folder) = plugin_folder(&dir, &self.plugin_catalog())?;
        seq_mcp::plugins::preview(&folder)
    }

    /// Install the plugin at `dir`: a folder, a git URL cloned into a temp folder and checked the same way,
    /// or a [`Api::plugin_catalog`] id resolved to its entry's source first.
    /// Its files are checked and copied under the data folder and it registers as a connector, enabled for no
    /// agent until the person switches it on — a `kind: "sync"` manifest also registers a corpus source.
    /// `secrets` must name exactly the secrets [`Api::plugin_preview`] listed. Errors leave nothing behind.
    pub async fn plugin_install(
        &self,
        dir: String,
        secrets: Option<Vec<sequence_core::connectors::SecretValue>>,
    ) -> R<sequence_core::connectors::Connector> {
        let (_keep, folder) = plugin_folder(&dir, &self.plugin_catalog())?;
        let c = {
            let store = self.store.lock().unwrap();
            seq_mcp::plugins::install(
                &folder,
                &crate::live::data_dir(),
                &store,
                &crate::connectors::Vault,
                &secrets.unwrap_or_default(),
            )?
        };
        crate::connectors::changed(self);
        Ok(c)
    }

    /// Remove an installed plugin by its plugin id: its connector, secrets and every kept version.
    /// `removed` is false when no such plugin is installed; `unremoved_secrets` names any secret the credential store
    /// would not delete (the plugin is gone either way).
    pub fn plugin_uninstall(&self, id: String) -> R<seq_mcp::plugins::Uninstalled> {
        let (removed, connector) = {
            let store = self.store.lock().unwrap();
            let connector = store
                .connectors()
                .map_err(crate::e)?
                .into_iter()
                .find(|c| c.extra["plugin"]["id"].as_str() == Some(id.as_str()));
            let removed = seq_mcp::plugins::uninstall_reporting(
                &id,
                &crate::live::data_dir(),
                &store,
                &crate::connectors::Vault,
            )?;
            (removed, connector)
        };
        if let Some(c) = connector {
            self.hub.forget_connector(&c.id);
        }
        crate::connectors::changed(self);
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NoEvents;
    use sequence_core::approval::{ApprovalHub, Mode};
    use sequence_core::event::{AgentEvent, StepKind, StepStatus};
    use sequence_core::runlog::{self, RunLog};
    use sequence_core::sync::Mutex;
    use sequence_core::Store;
    use std::path::PathBuf;
    use std::sync::Arc;

    #[test]
    fn a_threads_log_receipts_through_the_api() {
        let dir = tempfile::tempdir().unwrap();
        let (hub, _) = ApprovalHub::new(Mode::Ask);
        let api = Api {
            store: Arc::new(Mutex::new(
                Store::open(dir.path().join("sequence.db")).unwrap(),
            )),
            trace_db_path: None,
            hub,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(NoEvents),
            live: Default::default(),
        };
        let t = api
            .store
            .lock()
            .unwrap()
            .create_thread("hi", "claude", None)
            .unwrap();
        RunLog::at(dir.path().join("runlogs"))
            .append(
                t,
                runlog::from_event(
                    "claude",
                    &AgentEvent::Step {
                        place: None,
                        kind: StepKind::Tool,
                        label: "Wrote".into(),
                        target: "a.rs".into(),
                        status: StepStatus::Running,
                        id: None,
                        detail: None,
                        added: None,
                        removed: None,
                        patch: None,
                        exit_code: None,
                        output_hash: None,
                        duration_ms: None,
                        output: None,
                        output_bytes: None,
                        tool: None,
                        result: None,
                    },
                )
                .unwrap(),
            )
            .unwrap();
        let r = api.run_receipt(t).unwrap();
        assert_eq!(r.tool_calls["Wrote"], 1);
        assert_eq!(r.files_written, ["a.rs"]);
        // A thread with no log yet receipts empty.
        assert_eq!(api.run_receipt(t + 1).unwrap(), Receipt::default());
    }

    /// A catalog id resolves to its entry's source: a fixture entry naming a local `*.git` repo (real `git`,
    /// local files only) is cloned and reads through the same verified path. An id the catalog does not have
    /// is refused by name, before any clone runs.
    #[test]
    fn a_catalog_id_resolves_to_its_source() {
        let work = tempfile::tempdir().unwrap();
        let repo = work.path().join("fixture.git");
        std::fs::create_dir_all(repo.join("bin")).unwrap();
        let body = b"#!/bin/sh\n";
        std::fs::write(repo.join("bin/plugin"), body).unwrap();
        use sha2::{Digest, Sha256};
        let sha: String = Sha256::digest(body)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let m = serde_json::json!({
            "id": "fixture", "name": "Fixture", "version": "1",
            "tools": [{"name": "look", "description": "Reads", "input_schema": {}, "risk": "ask"}],
            "secrets": [], "entry": "bin/plugin",
            "files": [{"path": "bin/plugin", "sha256": sha}]
        });
        std::fs::write(repo.join("plugin.json"), m.to_string()).unwrap();
        let git = |args: &[&str]| {
            let mut c = std::process::Command::new("git");
            c.args(["-c", "user.email=t@t", "-c", "user.name=t"])
                .args(args)
                .current_dir(&repo);
            sequence_core::process::hide_console(&mut c);
            assert!(c.status().unwrap().success(), "git {args:?}");
        };
        git(&["init", "--quiet"]);
        git(&["add", "-A"]);
        git(&["commit", "--quiet", "-m", "x"]);

        let url = repo.to_string_lossy().into_owned();
        let catalog = [crate::catalog::Entry {
            id: "fixture",
            name: "Fixture",
            url: &url,
            note: "",
        }];
        let (_keep, folder) = plugin_folder("fixture", &catalog).unwrap();
        let p = seq_mcp::plugins::preview(&folder).unwrap();
        assert_eq!((p.id.as_str(), p.version.as_str()), ("fixture", "1"));

        let e = plugin_folder("zzz", &catalog).unwrap_err();
        assert!(e.contains("zzz"), "{e}");

        // The id is trimmed, an empty one is refused by what it lacks, and an id wins over a same-named folder
        // under the working directory (cargo runs this test in the crate folder, which has `src/`).
        let (_keep, folder) = plugin_folder("  fixture\n", &catalog).unwrap();
        assert!(folder.join("plugin.json").is_file());
        let e = plugin_folder("  ", &catalog).unwrap_err();
        assert!(e.contains("no plugin given"), "{e}");
        assert!(
            std::path::Path::new("src").is_dir(),
            "the shadowed folder exists"
        );
        let shadow = [crate::catalog::Entry {
            id: "src",
            ..catalog[0].clone()
        }];
        let (keep, folder) = plugin_folder("src", &shadow).unwrap();
        assert!(
            keep.is_some() && folder.join("plugin.json").is_file(),
            "the catalog's clone, not ./src"
        );
    }
}
