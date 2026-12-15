//! Control plane, gates, skills and rules-file commands. Thin wrappers over `sequence-core`:
//! the storage and the hook logic live (and are tested) there. Arguments are snake_case on the wire.
//! `project` is the project folder; absent or empty means the working directory, a path that is not a folder is an error.
use super::{e, project_key, Api, R};
use sequence_core::control::{ControlItem, Gate, GateRun};
use sequence_core::gatehook::{self, HookStatus};
use sequence_core::projectfiles::{self, RuleFile};
use sequence_core::skills::{self, Skill};
use std::path::PathBuf;

/// The folder a project command works in: the one named, else the working directory. A named path that is not a
/// folder is an error, never a silent fallback (gates, hooks and rules files would land in the app's own folder).
pub fn project_dir(project: &Option<String>) -> R<PathBuf> {
    resolve_project_dir(project.as_deref(), std::env::current_dir().ok())
}

fn resolve_project_dir(project: Option<&str>, cwd: Option<PathBuf>) -> R<PathBuf> {
    match project.filter(|p| !p.trim().is_empty()) {
        Some(p) => {
            let d = PathBuf::from(p);
            if d.is_dir() {
                Ok(d)
            } else {
                Err(format!("The project folder {p} does not exist"))
            }
        }
        None => cwd.ok_or_else(|| "The working directory is not available".to_string()),
    }
}

/// Refresh the gate list the installed hooks read, after a write. A folder that is not a git repository has no hooks
/// to read it: its gates still run from Run now and at the end of a turn, so there is nothing to refresh and the write
/// is not an error.
fn sync_hooks(dir: &std::path::Path, gates: &[Gate]) -> R<()> {
    if !gatehook::hook_status(dir).is_repo {
        return Ok(());
    }
    gatehook::sync_config(dir, gates)
}

fn gate_hook_seqd_path() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    stable_hook_sidecar(&exe)
}

fn stable_hook_sidecar(exe: &std::path::Path) -> PathBuf {
    let name = format!("seqd{}", std::env::consts::EXE_SUFFIX);
    #[cfg(unix)]
    if let Some(parent) = exe.parent() {
        for install_root in parent.ancestors() {
            let current = install_root.join("current");
            let is_link = std::fs::symlink_metadata(&current)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);
            if !is_link {
                continue;
            }
            let app = current.join(format!("sequence-next{}", std::env::consts::EXE_SUFFIX));
            let sidecar = current.join(&name);
            let inside_root = std::fs::canonicalize(&app)
                .ok()
                .zip(std::fs::canonicalize(install_root).ok())
                .is_some_and(|(app, root)| app.starts_with(root));
            if inside_root && app.is_file() && sidecar.is_file() {
                return sidecar;
            }
        }
    }
    exe.with_file_name(name)
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
    crate::rt::spawn_blocking(f).await.map_err(e)?
}

impl Api {
    pub fn control_list(&self, kind: String, project: Option<String>) -> R<Vec<ControlItem>> {
        self.store
            .lock()
            .unwrap()
            .control_items(&project_key(project), &kind)
    }

    pub fn control_put(&self, item: ControlItem, project: Option<String>) -> R<ControlItem> {
        let out = self
            .store
            .lock()
            .unwrap()
            .control_put(&project_key(project), &item)?;
        if out.kind == "automation" {
            if let Some(live) = self.live.get() {
                live.automations_wake.notify_one();
            }
        }
        Ok(out)
    }

    pub fn control_toggle(&self, id: String, enabled: bool, project: Option<String>) -> R<bool> {
        let changed =
            self.store
                .lock()
                .unwrap()
                .control_set_enabled(&project_key(project), &id, enabled)?;
        if changed {
            if let Some(live) = self.live.get() {
                live.automations_wake.notify_one();
            }
        }
        Ok(changed)
    }

    pub fn control_delete(&self, id: String, project: Option<String>) -> R<bool> {
        let deleted = self
            .store
            .lock()
            .unwrap()
            .control_delete(&project_key(project), &id)?;
        if deleted {
            if let Some(live) = self.live.get() {
                live.automations_wake.notify_one();
            }
        }
        Ok(deleted)
    }

    pub fn gates_list(&self, project: Option<String>) -> R<Vec<Gate>> {
        self.store.lock().unwrap().gates(&project_key(project))
    }

    /// Save a gate and refresh the list the installed hooks read.
    pub async fn gate_put(&self, gate: serde_json::Value, project: Option<String>) -> R<Gate> {
        let gate = sequence_core::control::validate_gate_definition(&gate)?;
        let key = project_key(project.clone());
        let dir = project_dir(&project)?; // before anything is stored: a missing folder saves nothing
        let (saved, all) = {
            let s = self.store.lock().unwrap();
            let saved = s.gate_put(&key, &gate)?;
            (saved, s.gates(&key)?)
        };
        blocking(move || sync_hooks(&dir, &all).map(|_| saved)).await
    }

    pub async fn gate_delete(&self, id: String, project: Option<String>) -> R<bool> {
        let key = project_key(project.clone());
        let dir = project_dir(&project)?;
        let (gone, all) = {
            let s = self.store.lock().unwrap();
            (s.gate_delete(&key, &id)?, s.gates(&key)?)
        };
        blocking(move || sync_hooks(&dir, &all).map(|_| gone)).await
    }

    /// Newest first. Results the git hooks left behind are moved into the store first.
    pub async fn gate_runs(
        &self,
        limit: Option<usize>,
        project: Option<String>,
    ) -> R<Vec<GateRun>> {
        let key = project_key(project.clone());
        let store = self.store.clone();
        let dir = project_dir(&project)?;
        blocking(move || {
            let s = store.lock().unwrap();
            // Not a repository, or no hooks yet: nothing to move, which is fine.
            let _ = gatehook::ingest(&s, &key, &dir);
            s.gate_runs(&key, limit.unwrap_or(20).min(500))
        })
        .await
    }

    /// Run a gate's command now. The command runs without holding the store.
    pub async fn gate_run_now(
        &self,
        id: String,
        branch: Option<String>,
        project: Option<String>,
    ) -> R<GateRun> {
        let key = project_key(project.clone());
        let store = self.store.clone();
        let dir = project_dir(&project)?;
        blocking(move || {
            let gate = store
                .lock()
                .unwrap()
                .gates(&key)?
                .into_iter()
                .find(|g| g.id == id)
                .ok_or("That gate no longer exists")?;
            let run =
                gatehook::run_gate(&dir, &gate, &branch.unwrap_or_else(|| gate.branch.clone()))?;
            let s = store.lock().unwrap();
            let rid = s.gate_record_run(&key, &run)?;
            s.gate_runs(&key, 5)?
                .into_iter()
                .find(|r| r.id == rid)
                .ok_or_else(|| "run was not stored".to_string())
        })
        .await
    }

    /// Whether this build can install the hooks: they call the `seqd` helper that ships beside the app, and an install
    /// without it is refused. A screen reads this before it offers Install.
    pub fn gate_hook_helper() -> bool {
        gate_hook_seqd_path().is_file()
    }

    pub async fn gate_hook_status(project: Option<String>) -> R<HookStatus> {
        let dir = project_dir(&project)?;
        blocking(move || Ok(gatehook::hook_status(&dir))).await
    }

    /// Writes `pre-push` and `post-merge` into the repository's hooks folder. `confirm` must be true: the UI asks first.
    pub async fn gate_hook_install(&self, confirm: bool, project: Option<String>) -> R<HookStatus> {
        let key = project_key(project.clone());
        let gates = self.store.lock().unwrap().gates(&key)?;
        let dir = project_dir(&project)?;
        let seqd = gate_hook_seqd_path();
        blocking(move || gatehook::hook_install_bounded(&dir, &gates, confirm, &seqd)).await
    }

    pub async fn gate_hook_remove(project: Option<String>) -> R<HookStatus> {
        let dir = project_dir(&project)?;
        blocking(move || gatehook::hook_remove(&dir)).await
    }

    /// Skills from `<project>/.claude/skills` and `~/.claude/skills` (names and descriptions only), then the ones Sequence
    /// ships (scope "sequence", read-only until copied with `skills_import` source "sequence").
    pub async fn skills_list(project: Option<String>) -> R<Vec<Skill>> {
        let dir = project_dir(&project)?;
        blocking(move || {
            Ok(skills::list_with_builtins(
                Some(&dir),
                skills::home_dir().as_deref(),
            ))
        })
        .await
    }

    /// Skills other agents read (`.agents/skills`, `~/.codex/skills`) that Claude Code does not have: names and headers only.
    pub async fn skills_import_scan(project: Option<String>) -> R<Vec<skills::Importable>> {
        let dir = project_dir(&project)?;
        blocking(move || {
            Ok(skills::import_candidates(
                Some(&dir),
                skills::home_dir().as_deref(),
            ))
        })
        .await
    }

    /// Copy one of those into Claude Code's skills folder for its scope. Named by source, scope and folder, never by a path.
    pub async fn skills_import(
        source: String,
        scope: String,
        dir: String,
        project: Option<String>,
    ) -> R<Skill> {
        let proj = project_dir(&project)?;
        blocking(move || {
            skills::import_skill(
                Some(&proj),
                skills::home_dir().as_deref(),
                &source,
                &scope,
                &dir,
            )
        })
        .await
    }

    /// Switch one of the person's skills on or off (ticket 76): its folder moves between `.claude/skills` and
    /// `.claude/skills-off`. Named by scope and folder, never by a path.
    pub async fn skill_set_enabled(
        scope: String,
        dir: String,
        enabled: bool,
        project: Option<String>,
    ) -> R<Skill> {
        let proj = project_dir(&project)?;
        blocking(move || {
            skills::set_enabled(
                Some(&proj),
                skills::home_dir().as_deref(),
                &scope,
                &dir,
                enabled,
            )
        })
        .await
    }

    /// Remove one of the person's skills (ticket 76): that one folder, on or off. Named by scope and folder, never by a path.
    pub async fn skill_remove(scope: String, dir: String, project: Option<String>) -> R<()> {
        let proj = project_dir(&project)?;
        blocking(move || {
            skills::remove_skill(Some(&proj), skills::home_dir().as_deref(), &scope, &dir)
        })
        .await
    }

    /// Create a skill folder with a SKILL.md. `scope` is "project" or "user" (the personal ~/.claude/skills).
    pub async fn skill_create(
        name: String,
        description: String,
        scope: String,
        project: Option<String>,
    ) -> R<Skill> {
        let root = if scope == "user" {
            skills::home_dir().ok_or("Could not find your home folder")?
        } else {
            project_dir(&project)?
        };
        blocking(move || skills::create_skill(&root, &name, &description, &scope)).await
    }

    /// Open a file the chat named, if it is a regular file inside the project folder.
    pub async fn file_preview(
        path: String,
        project: Option<String>,
    ) -> R<sequence_core::fsx::Preview> {
        let dir = project_dir(&project)?;
        super::blocking(move || sequence_core::fsx::preview_in(&dir, &path)).await
    }

    /// A picture a page of blocks shows, if it is an image file inside the project folder: its MIME type and its bytes
    /// as base64 (the app's window draws only `data:` pictures).
    pub async fn file_image(path: String, project: Option<String>) -> R<serde_json::Value> {
        use base64::Engine;
        let dir = project_dir(&project)?;
        let (mime, bytes) =
            super::blocking(move || sequence_core::fsx::image_in(&dir, &path)).await?;
        Ok(serde_json::json!({
            "mime": mime,
            "data": base64::engine::general_purpose::STANDARD.encode(bytes),
        }))
    }

    pub async fn rules_files(project: Option<String>) -> R<Vec<RuleFile>> {
        let dir = project_dir(&project)?;
        blocking(move || Ok(projectfiles::rule_files(&dir))).await
    }

    pub async fn rules_save(path: String, text: String, project: Option<String>) -> R<RuleFile> {
        let dir = project_dir(&project)?;
        blocking(move || projectfiles::save_rule_file(&dir, &path, &text)).await
    }
}

// Memory notes are written with `memory_remember` and forgotten with `memory_forget` (lib.rs); the Rules page uses both.

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn hook_sidecar_uses_the_stable_current_link_for_a_versioned_app() {
        let root = std::env::temp_dir().join(format!("seq-hook-path-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let v1 = root.join("1");
        let v2 = root.join("2");
        std::fs::create_dir_all(&v1).unwrap();
        std::fs::create_dir_all(&v2).unwrap();
        std::fs::write(v1.join("sequence-next"), "app 1").unwrap();
        std::fs::write(v1.join("seqd"), "sidecar 1").unwrap();
        std::fs::write(v2.join("sequence-next"), "app 2").unwrap();
        std::fs::write(v2.join("seqd"), "sidecar 2").unwrap();
        let current = root.join("current");
        std::os::unix::fs::symlink(&v1, &current).unwrap();

        let embedded = stable_hook_sidecar(&v1.join("sequence-next"));
        assert_eq!(embedded, current.join("seqd"));
        std::fs::remove_file(&current).unwrap();
        std::os::unix::fs::symlink(&v2, &current).unwrap();
        assert_eq!(std::fs::read_to_string(&embedded).unwrap(), "sidecar 2");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_project_path_that_is_not_a_folder_is_an_error_not_the_working_directory() {
        let cwd = Some(std::env::temp_dir());
        let here = std::env::temp_dir();
        assert_eq!(resolve_project_dir(None, cwd.clone()).unwrap(), here);
        assert_eq!(resolve_project_dir(Some(""), cwd.clone()).unwrap(), here);
        assert_eq!(
            resolve_project_dir(Some(here.to_str().unwrap()), None).unwrap(),
            here
        );
        let gone = here.join("seq-no-such-folder-9f3a");
        let err = resolve_project_dir(Some(gone.to_str().unwrap()), cwd.clone()).unwrap_err();
        assert!(err.contains("does not exist"), "{err}");
        let file = std::env::current_exe().unwrap();
        assert!(resolve_project_dir(Some(file.to_str().unwrap()), cwd).is_err());
        assert!(resolve_project_dir(None, None).is_err());
    }
}
