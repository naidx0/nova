//! New projects the way T3 Code makes them (plan section 16, Q1): a repository cloned into a new or empty folder, or a
//! new folder with git, a README and a first commit. Each returns the folder; the app adds it as a project and links it
//! into the workspace the way a chosen folder is (`workspace::add_folder` in the native app).
use super::{Api, R};
use std::path::{Path, PathBuf};
use std::process::Command;

/// What a new project made: its folder, and a note when part of it did not happen (a new project whose first commit
/// git refused, most often because no name and email are set for git). The folder is kept either way.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct NewFolder {
    pub path: String,
    pub note: Option<String>,
}

/// The URL git clones and the folder name it lands in, from what the person typed: a URL (`https://`, `http://`,
/// `ssh://`, `git://`, `file://`), an ssh address (`git@host:owner/repo`), a GitHub repository as `owner/repo` or
/// `github.com/owner/repo`, or a repository folder on this computer.
pub fn clone_source(source: &str) -> R<(String, String)> {
    let s = source.trim();
    if s.is_empty() {
        return Err("Type a repository: its URL, or owner/repo for one on GitHub.".into());
    }
    if s.starts_with('-') || s.chars().any(char::is_control) {
        return Err(format!("{s} is not a repository address."));
    }
    let url = if ["https://", "http://", "ssh://", "git://", "file://"]
        .iter()
        .any(|p| s.starts_with(p))
        || is_scp(s)
    {
        s.to_string()
    } else if let Some(rest) = s.strip_prefix("github.com/") {
        github(rest)
            .ok_or_else(|| format!("{s} is not a GitHub repository (github.com/owner/repo)."))?
    } else if Path::new(s).is_absolute() {
        if !Path::new(s).is_dir() {
            return Err(format!("There is no folder {s}."));
        }
        s.to_string()
    } else {
        github(s).ok_or_else(|| {
            format!(
                "{s} is not a repository address. Type its URL, or owner/repo for one on GitHub."
            )
        })?
    };
    let name =
        folder_name(&url).ok_or_else(|| format!("{s} does not end in a repository name."))?;
    Ok((url, name))
}

/// `user@host:path` with no scheme (git's scp form); a Windows drive (`C:\`) is not one.
fn is_scp(s: &str) -> bool {
    match (s.find('@'), s.find(':')) {
        (Some(at), Some(colon)) => at < colon && !s[..colon].contains('/'),
        _ => false,
    }
}

/// `owner/repo` (GitHub's own characters) as its https clone URL.
fn github(s: &str) -> Option<String> {
    let s = s.trim_end_matches('/');
    let s = s.strip_suffix(".git").unwrap_or(s);
    let (owner, repo) = s.split_once('/')?;
    let owner_ok = !owner.is_empty()
        && !owner.starts_with('-')
        && owner.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let repo_ok = !repo.is_empty()
        && repo != "."
        && repo != ".."
        && repo
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    (owner_ok && repo_ok).then(|| format!("https://github.com/{owner}/{repo}.git"))
}

/// The last part of a clone URL less `.git`: the folder git would make.
fn folder_name(url: &str) -> Option<String> {
    let tail = url
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\', ':'])
        .next()?;
    let name = tail.strip_suffix(".git").unwrap_or(tail);
    (!name.is_empty() && name != "." && name != "..").then(|| name.to_string())
}

/// A new project's name as its folder name: one folder, no path.
pub fn plain_name(name: &str) -> R<String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("Give the project a name.".into());
    }
    if n == "." || n == ".." || n.contains(['/', '\\']) || n.chars().any(char::is_control) {
        return Err(format!(
            "{n} cannot be a folder name. Use letters, numbers, dashes or spaces."
        ));
    }
    Ok(n.to_string())
}

/// `parent/name`, refused when the parent is not a folder or `name` is already there with something in it.
fn target(parent: &Path, name: &str) -> R<PathBuf> {
    if !parent.is_dir() {
        return Err(format!("There is no folder {}.", parent.display()));
    }
    let dest = parent.join(name);
    if dest.exists() {
        let empty = dest.is_dir()
            && std::fs::read_dir(&dest)
                .map(|mut d| d.next().is_none())
                .unwrap_or(false);
        if !empty {
            return Err(format!(
                "{} is already there. Pick another name or place.",
                dest.display()
            ));
        }
    }
    Ok(dest)
}

/// git, never waiting on a prompt: no password question in a terminal, ssh in batch mode.
fn git(dir: Option<&Path>) -> Command {
    let mut c = Command::new("git");
    if let Some(d) = dir {
        c.current_dir(d);
    }
    c.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
    sequence_core::process::hide_console(&mut c);
    c
}

fn run(mut c: Command, what: &str) -> R<()> {
    let out = c.output().map_err(|e| format!("git did not run: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&out.stderr);
    let said = said.trim();
    Err(if said.is_empty() {
        format!("{what} did not finish.")
    } else {
        format!("{what} did not finish: {said}")
    })
}

/// Clone `source` ([`clone_source`]) into `parent`, in a folder named for the repository. Blocking (git).
pub fn clone_into(source: &str, parent: &Path) -> R<NewFolder> {
    clone_into_with(source, parent, &[])
}

/// [`clone_into`] with `env` set for git's run only (a sign-in's header, `github_import::auth_env`): it is never
/// written to the clone's config.
pub fn clone_into_with(source: &str, parent: &Path, env: &[(String, String)]) -> R<NewFolder> {
    let (url, name) = clone_source(source)?;
    let dest = target(parent, &name)?;
    let made_here = !dest.exists();
    let mut c = git(None);
    c.envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    c.args(["clone", "--quiet", "--"]).arg(&url).arg(&dest);
    if let Err(e) = run(c, &format!("Cloning {}", source.trim())) {
        if made_here {
            let _ = std::fs::remove_dir_all(&dest);
        }
        return Err(e);
    }
    Ok(NewFolder {
        path: dest.to_string_lossy().into_owned(),
        note: None,
    })
}

/// Make the project `name` in `parent`: the folder, `git init` on `main`, a README naming it and a first commit.
/// `ident` names the committer for this one commit (tests); `None` uses the person's git settings. Blocking (git).
pub fn create_in(name: &str, parent: &Path, ident: Option<(&str, &str)>) -> R<NewFolder> {
    let name = plain_name(name)?;
    let dest = target(parent, &name)?;
    std::fs::create_dir_all(&dest)
        .map_err(|e| format!("Could not make {}: {e}", dest.display()))?;
    let path = dest.to_string_lossy().into_owned();
    let mut init = git(Some(&dest));
    init.args(["-c", "init.defaultBranch=main", "init", "--quiet"]);
    if let Err(e) = run(init, "Starting git") {
        return Ok(NewFolder {
            path,
            note: Some(e),
        });
    }
    std::fs::write(dest.join("README.md"), format!("# {name}\n"))
        .map_err(|e| format!("Could not write the README in {}: {e}", dest.display()))?;
    let mut add = git(Some(&dest));
    add.args(["add", "--", "README.md"]);
    let mut commit = git(Some(&dest));
    if let Some((who, mail)) = ident {
        commit
            .arg("-c")
            .arg(format!("user.name={who}"))
            .arg("-c")
            .arg(format!("user.email={mail}"));
    }
    commit
        .args(["commit", "--quiet", "-m"])
        .arg(format!("Start {name}"));
    let note = run(add, "Adding the README")
        .and_then(|()| run(commit, "The first commit"))
        .err();
    Ok(NewFolder { path, note })
}

/// A clone or a new folder can take minutes; it runs off the caller's thread with no time limit of its own (git's
/// prompts are off, so it cannot hang on one).
async fn off_thread<T: Send + 'static>(f: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
    crate::rt::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

impl Api {
    /// Clone a repository (a URL, `owner/repo` on GitHub, an ssh address or a repository folder) into a new folder
    /// under `parent`, named for the repository. The folder comes back; adding it as a project is the caller's.
    pub async fn project_clone(&self, source: String, parent: String) -> R<NewFolder> {
        off_thread(move || clone_into(&source, Path::new(&parent))).await
    }

    /// Make a new project folder `name` under `parent`, with git, a README and a first commit. The folder comes back,
    /// with a note when the commit could not be made; adding it as a project is the caller's.
    pub async fn project_create(&self, name: String, parent: String) -> R<NewFolder> {
        off_thread(move || create_in(&name, Path::new(&parent), None)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: Option<(&str, &str)> = Some(("Test", "test@example.com"));

    fn git_out(dir: &Path, args: &[&str]) -> String {
        let out = git(Some(dir)).args(args).output().unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    /// A repository with one commit, in its own temp folder.
    fn origin() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let made = create_in("shop", tmp.path(), ME).unwrap();
        assert_eq!(made.note, None, "the origin has its commit");
        let path = PathBuf::from(made.path);
        (tmp, path)
    }

    #[test]
    fn each_way_of_naming_a_repository_reads_as_its_clone_url_and_folder() {
        let cases = [
            ("naidx0/site", "https://github.com/naidx0/site.git", "site"),
            (
                "github.com/naidx0/site",
                "https://github.com/naidx0/site.git",
                "site",
            ),
            (
                "  naidx0/site.git  ",
                "https://github.com/naidx0/site.git",
                "site",
            ),
            (
                "https://gitlab.com/team/app.git",
                "https://gitlab.com/team/app.git",
                "app",
            ),
            (
                "https://github.com/naidx0/site/",
                "https://github.com/naidx0/site/",
                "site",
            ),
            (
                "git@github.com:naidx0/site.git",
                "git@github.com:naidx0/site.git",
                "site",
            ),
            (
                "ssh://git@host.example/srv/repo.git",
                "ssh://git@host.example/srv/repo.git",
                "repo",
            ),
        ];
        for (typed, url, name) in cases {
            assert_eq!(
                clone_source(typed),
                Ok((url.to_string(), name.to_string())),
                "{typed}"
            );
        }
    }

    #[test]
    fn what_is_not_a_repository_is_refused_by_name() {
        for bad in [
            "",
            "   ",
            "--upload-pack=x",
            "site",
            "a/b/c",
            "owner/..",
            "/no/such/folder/anywhere",
            "github.com/x",
        ] {
            assert!(clone_source(bad).is_err(), "{bad:?} is refused");
        }
    }

    #[test]
    fn a_repository_clones_into_a_folder_named_for_it_and_keeps_its_history() {
        let (_o, from) = origin();
        let into = tempfile::tempdir().unwrap();
        let made = clone_into(&from.to_string_lossy(), into.path()).unwrap();
        let dest = into.path().join("shop");
        assert_eq!(
            made,
            NewFolder {
                path: dest.to_string_lossy().into_owned(),
                note: None
            }
        );
        assert!(dest.join("README.md").is_file(), "the files came across");
        assert_eq!(
            git_out(&dest, &["log", "--format=%s"]),
            "Start shop",
            "with its history"
        );
    }

    #[test]
    fn a_clone_never_lands_on_a_folder_with_something_in_it() {
        let (_o, from) = origin();
        let into = tempfile::tempdir().unwrap();
        std::fs::create_dir(into.path().join("shop")).unwrap();
        std::fs::write(into.path().join("shop/notes.txt"), "mine").unwrap();
        let err = clone_into(&from.to_string_lossy(), into.path()).unwrap_err();
        assert!(err.contains("is already there"), "{err}");
        assert_eq!(
            std::fs::read_to_string(into.path().join("shop/notes.txt")).unwrap(),
            "mine",
            "left as it was"
        );
        // An empty folder of that name is a fine place.
        std::fs::remove_file(into.path().join("shop/notes.txt")).unwrap();
        assert!(clone_into(&from.to_string_lossy(), into.path()).is_ok());
    }

    #[test]
    fn a_clone_that_fails_leaves_no_folder_behind() {
        let into = tempfile::tempdir().unwrap();
        let err = clone_into("file:///no/such/repository/anywhere.git", into.path()).unwrap_err();
        assert!(
            err.starts_with("Cloning file:///no/such/repository/anywhere.git did not finish"),
            "{err}"
        );
        assert!(
            !into.path().join("anywhere").exists(),
            "the half-made folder is gone"
        );
    }

    #[test]
    fn a_new_project_is_a_folder_with_git_a_readme_and_a_first_commit_on_main() {
        let tmp = tempfile::tempdir().unwrap();
        let made = create_in(" Field notes ", tmp.path(), ME).unwrap();
        let dest = tmp.path().join("Field notes");
        assert_eq!(
            made,
            NewFolder {
                path: dest.to_string_lossy().into_owned(),
                note: None
            }
        );
        assert_eq!(
            std::fs::read_to_string(dest.join("README.md")).unwrap(),
            "# Field notes\n"
        );
        assert_eq!(git_out(&dest, &["log", "--format=%s"]), "Start Field notes");
        assert_eq!(git_out(&dest, &["branch", "--show-current"]), "main");
        assert_eq!(
            git_out(&dest, &["status", "--porcelain"]),
            "",
            "nothing left uncommitted"
        );
    }

    #[test]
    fn a_new_project_needs_a_plain_name_and_a_free_place() {
        let tmp = tempfile::tempdir().unwrap();
        for bad in ["", "  ", ".", "..", "a/b", "a\\b"] {
            assert!(
                create_in(bad, tmp.path(), ME).is_err(),
                "{bad:?} is refused"
            );
        }
        create_in("site", tmp.path(), ME).unwrap();
        let err = create_in("site", tmp.path(), ME).unwrap_err();
        assert!(err.contains("is already there"), "{err}");
        let err = create_in("site", &tmp.path().join("nowhere"), ME).unwrap_err();
        assert!(err.starts_with("There is no folder"), "{err}");
    }
}
