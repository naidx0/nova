//! The folder an agent runs in (issue 1169). Codex's workspace-write sandbox can write everything under it, so an agent
//! never starts in a folder that holds Sequence's own settings: the data folder (`agent-settings.json`, the approvals
//! socket), the store (`sequence.db` and its approval rules), a parent of either (the home folder, `/Users`, `/`), or a
//! folder inside either, except the worktrees Sequence makes for side threads in `<data>/worktrees`.
//! Every agent process starts through [`check`]: `seq_providers::open` for sessions (every provider, in the app and in
//! seqd), [`crate::runner::AgentRun::spawn`] for one-shot runs.
use std::path::{Component, Path, PathBuf};

/// What a refused run says, as the turn's whole error.
pub const REFUSED: &str =
    "Sequence can't run agents in a folder that holds its own settings. Pick a different project folder.";

/// The app's identifier: its store is `<OS app-data folder>/<STORE_ID>` (`nova_data::boot::IDENTIFIER`).
pub const STORE_ID: &str = "app.sequence.next";

/// `p` as the file system resolves it: its deepest existing parent canonicalized (links followed), the rest kept.
fn real(p: &Path) -> PathBuf {
    p.ancestors()
        .find_map(|a| Some(std::fs::canonicalize(a).ok()?.join(p.strip_prefix(a).ok()?)))
        .unwrap_or_else(|| p.to_path_buf())
}

/// Whether no agent may run in `folder`, given Sequence's `data` folder and every folder it keeps its own data in
/// (`protected`, the data folder among them). Compared by whole names after links are followed: a link to a refused
/// folder is refused, and `~/.sequence-work` is not `~/.sequence`. A `..` left after a missing folder cannot be
/// judged by name (`code/missing/../../.sequence`), so it is refused.
pub fn refused_in(folder: &Path, data: &Path, protected: &[PathBuf]) -> bool {
    let folder = real(folder);
    if folder.parent().is_none() || folder.components().any(|c| c == Component::ParentDir) {
        return true;
    }
    if folder.starts_with(real(data).join(crate::worktree::FOLDER)) {
        return false;
    }
    protected
        .iter()
        .map(|p| real(p))
        .any(|p| p.starts_with(&folder) || folder.starts_with(&p))
}

/// This process's own folders: the data folder (`SEQUENCE_DATA`, else `~/.sequence`), and every folder Sequence keeps
/// its data in, the data folder first, then the app's store in the OS app-data folder and a debug profile's store
/// (`SEQUENCE_DEBUG_PROFILE`). No home folder is an error.
pub fn own_folders() -> Result<(PathBuf, Vec<PathBuf>), String> {
    let env = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let home = crate::fakeguard::user_home()?;
    let data = env("SEQUENCE_DATA").unwrap_or_else(|| home.join(".sequence"));
    let app_data = if cfg!(windows) {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        Some(home.join("Library/Application Support"))
    } else {
        env("XDG_DATA_HOME").or_else(|| Some(home.join(".local/share")))
    };
    let mut protected = vec![data.clone()];
    protected.extend(app_data.map(|d| d.join(STORE_ID)));
    protected.extend(env("SEQUENCE_DEBUG_PROFILE").map(|p| p.join("app")));
    Ok((data, protected))
}

/// [`refused_in`] on this process's folders ([`own_folders`]).
pub fn check(folder: &Path) -> Result<(), String> {
    let (data, protected) = own_folders()?;
    if refused_in(folder, &data, &protected) {
        Err(REFUSED.into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The folders of a person whose home is `home`: the data folder and the store in the macOS app-data folder.
    fn app_paths(home: &Path) -> (PathBuf, PathBuf) {
        (
            home.join(".sequence"),
            home.join("Library/Application Support").join(STORE_ID),
        )
    }

    /// rev1165_gap: every folder whose Codex workspace-write run could write the approvals
    /// socket, the short one in the data folder (`<data>/s`, PR 1165) or the one beside the store, is refused: the 11
    /// parents of the two sockets, `/` and the home folder among them.
    #[test]
    fn rev1165_gap_no_folder_that_reaches_the_socket_is_accepted() {
        let home = PathBuf::from("/Users").join("u".repeat(40));
        let (data, store) = app_paths(&home);
        let protected = [data.clone(), store.clone()];
        let sock = data.join("s").join("0123456789abcdef.sock");
        let beside = store.join("approvals.sock");
        let folders: Vec<&Path> = [&sock, &beside]
            .into_iter()
            .flat_map(|s| s.ancestors().skip(1))
            .collect();
        assert_eq!(folders.len(), 11, "{folders:?}");
        let open: Vec<_> = folders
            .iter()
            .filter(|f| !refused_in(f, &data, &protected))
            .collect();
        assert!(open.is_empty(), "{} accepted: {open:?}", open.len());
    }

    /// A project folder in its own place runs, and so does a side thread's worktree in the data folder; a folder that
    /// only starts with the data folder's name is not the data folder.
    #[test]
    fn a_project_folder_apart_from_the_app_folders_is_accepted() {
        let root = tempfile::tempdir().unwrap();
        let (data, store) = (root.path().join(".sequence"), root.path().join("app"));
        let project = root.path().join("code/app");
        let work = data.join(crate::worktree::FOLDER).join("app-1a2b/7");
        let sibling = root.path().join(".sequence-work");
        for d in [&data, &store, &project, &work, &sibling] {
            std::fs::create_dir_all(d).unwrap();
        }
        let protected = [data.clone(), store.clone()];
        for ok in [&project, &work, &sibling] {
            assert!(
                !refused_in(ok, &data, &protected),
                "{} is refused",
                ok.display()
            );
        }
        // 1174 review, LOW 2: `..` after a folder that does not exist is refused, whatever it names.
        let missing = project.join("missing/../../../.sequence");
        for no in [
            root.path(),
            &data,
            &store,
            &data.join("s"),
            &store.join("x"),
            &missing,
        ] {
            assert!(
                refused_in(no, &data, &protected),
                "{} is accepted",
                no.display()
            );
        }
    }

    /// A link to a refused folder is refused: the comparison follows it.
    #[cfg(unix)]
    #[test]
    fn a_link_to_a_refused_folder_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let (data, store) = (root.path().join("home/.sequence"), root.path().join("app"));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&store).unwrap();
        let protected = [data.clone(), store.clone()];
        for (name, to) in [
            ("to-home", root.path().join("home")),
            ("to-data", data.clone()),
            ("to-root", "/".into()),
        ] {
            let link = root.path().join(name);
            std::os::unix::fs::symlink(&to, &link).unwrap();
            assert!(refused_in(&link, &data, &protected), "{name} is accepted");
        }
    }
}
