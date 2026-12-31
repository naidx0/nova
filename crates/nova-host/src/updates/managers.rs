//! By which way a program came here that Nova can bring up to date: npm, a cask of Homebrew, scoop, or the installer of its
//! own maker. npm makes the new one beside the one that is there. The others change it themselves, so there Nova only says
//! when, and keeps the one before for as long as nobody knows whether the new one works.

use super::{answers, before};
use nova_agents::{
    makers,
    process::{self, Program},
    updates::{Package, Took},
};
use nova_model::files;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{runtime::Handle, task::spawn_blocking, time::timeout};

/// For an installer. Some programs have hundreds of megabytes.
const MAKES: Duration = Duration::from_secs(15 * 60);

/// Who says since when a version is public.
#[derive(Clone, Copy)]
pub enum Says<'a> {
    Npm(&'a str),
    GitHub(&'a str),
    Python(&'a str),
    /// The page of its own maker, by the name of the agent.
    Maker(&'a str),
}

/// By their names in brew and scoop. Of any other nobody could say how old a release is.
const KNOWN: [(&str, Says<'static>); 6] = [
    ("codex", Says::Npm("@openai/codex")),
    ("claude-code", Says::Npm("@anthropic-ai/claude-code")),
    ("claude-code@latest", Says::Npm("@anthropic-ai/claude-code")),
    ("devin-cli", Says::Maker("devin")),
    ("copilot-cli", Says::Npm("@github/copilot")),
    ("gh", Says::GitHub("cli/cli")),
];

/// It neither tells its makers that it ran, nor clears away what is still needed.
const QUIET: [(&str, &str); 3] =
    [("HOMEBREW_NO_ANALYTICS", "1"), ("HOMEBREW_NO_INSTALL_CLEANUP", "1"), ("HOMEBREW_NO_ENV_HINTS", "1")];

enum By {
    Npm(Arc<Package>),
    Brew,
    Scoop,
    Maker,
}

pub struct Put {
    /// One of its files, by which it is found again. In brew and scoop it lies in the folder of its version.
    pub file: PathBuf,
    /// All that is changed.
    pub folder: PathBuf,
    name: String,
    /// Empty: only the program itself knows it.
    pub has: String,
    by: By,
}

impl Put {
    /// The program that Nova starts under this name. `key`: whose it is.
    pub fn here(key: &str, name: &Path) -> Option<Self> {
        // Even behind an npm wrapper, OpenCode chooses how to upgrade the program it starts.
        let file = process::find(name)?.file()?;
        if key != "opencode"
            && let Some(put) = Self::of(&file)
        {
            return Some(put);
        }
        if !makers::put_it(key, &file) {
            return None;
        }
        Some(Self { file: process::way(name)?, folder: file, name: key.into(), has: String::new(), by: By::Maker })
    }

    /// One whose change did not come to its end. Nothing may lead to it any more. `keep`: what `notes` was told.
    pub fn again(key: &str, file: &Path, keep: &Path) -> Option<Self> {
        let theirs =
            || Self { file: file.into(), folder: file.into(), name: key.into(), has: String::new(), by: By::Maker };
        if before::has_kept(keep) { Some(theirs()) } else { Self::of(file) }
    }

    fn verb(&self) -> &'static str {
        if self.name == "opencode" { "upgrade" } else { "update" }
    }

    /// It becomes the new one while it is fetched, and nobody can say when.
    pub fn at_once(&self) -> bool {
        matches!(self.by, By::Maker)
    }

    /// Before `fetches` of such a one.
    pub async fn notes(&self, keep: &Path) -> Result<(), String> {
        let (way, file, keep) = (self.file.clone(), self.folder.clone(), keep.to_owned());
        let done = spawn_blocking(move || before::keeps(&way, &file, &keep)).await.map_err(|e| e.to_string())?;
        done.map_err(|e| e.to_string())
    }

    pub fn of(file: &Path) -> Option<Self> {
        let file = shim(file).unwrap_or_else(|| file.into());
        let parts: Vec<&str> = file.iter().map(|it| it.to_str()).collect::<Option<_>>()?;
        let cask = parts.iter().position(|it| *it == "Caskroom").map(|at| (at + 1, By::Brew));
        if let Some((at, by)) =
            cask.or_else(|| Some((parts.windows(2).position(|it| it == ["scoop", "apps"])? + 2, By::Scoop)))
        {
            let (name, has) = (parts.get(at)?.to_string(), parts.get(at + 1)?.to_string());
            if !nova_agents::updates::is_name(&name) {
                return None;
            }
            return Some(Self { folder: parts[..=at].iter().collect(), name, has, by, file });
        }
        // Others that also use `node_modules` keep what is in them in another way.
        let theirs = parts.iter().any(|it| [".pnpm", "pnpm", ".bun", ".volta", "_npx"].contains(it));
        let it = Package::of(&file).filter(|_| !theirs)?;
        let (folder, name, has) = (it.folder().to_owned(), it.name().to_owned(), it.version().unwrap_or_default());
        Some(Self { file: folder.join("package.json"), folder, name, has, by: By::Npm(Arc::new(it)) })
    }

    pub fn says(&self) -> Option<Says<'_>> {
        match self.by {
            By::Npm(_) => Some(Says::Npm(&self.name)),
            By::Maker => Some(Says::Maker(&self.name)),
            _ => KNOWN.iter().find(|it| it.0 == self.name).map(|it| it.1),
        }
    }

    /// The one version that brew or scoop would bring now. They look for news themselves, unless Nova `only` wants to know.
    /// npm brings any.
    pub async fn offers(&self, only: bool) -> Result<Option<String>, String> {
        let version = match self.by {
            By::Npm(_) | By::Maker => return Ok(None),
            By::Brew => {
                let still = [("HOMEBREW_NO_AUTO_UPDATE", "1")];
                let quiet: Vec<_> = QUIET.into_iter().chain(still.into_iter().filter(|_| only)).collect();
                let args = ["outdated", "--cask", "--greedy", "--json=v2", &self.name];
                let said = program("brew")?
                    .prints(&args, &std::env::temp_dir(), &quiet, MAKES)
                    .await
                    .ok_or("It did not answer.")?;
                let said: Value = serde_json::from_str(&said).map_err(|e| e.to_string())?;
                // The list is empty when nothing is newer.
                said["casks"][0]["current_version"].clone()
            }
            By::Scoop => {
                if !only {
                    does("scoop", &["update"]).await?;
                }
                let read = |file: PathBuf| -> Result<Value, String> {
                    serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
                };
                let from = read(self.folder.join(&self.has).join("install.json"))?["bucket"]
                    .as_str()
                    .unwrap_or("main")
                    .to_owned();
                let root = self.folder.ancestors().nth(2).unwrap_or(&self.folder);
                read(root.join("buckets").join(from).join("bucket").join(format!("{}.json", self.name)))?["version"]
                    .clone()
            }
        };
        Ok(Some(version.as_str().unwrap_or(&self.has).into()))
    }

    /// Gets the new one ready, and the one that is there goes on as before. `name`: how the program is called in it.
    pub async fn fetches(&self, name: &str, version: &str) -> Took {
        let (by, args) = match &self.by {
            By::Npm(it) => {
                let (it, name, version, on) = (it.clone(), name.to_owned(), version.to_owned(), Handle::current());
                let made = spawn_blocking(move || {
                    let makes = |stage: &Path| {
                        let (place, what) = (stage.display().to_string(), format!("{}@{version}", it.name()));
                        let args = [
                            "install",
                            "--global",
                            "--prefix",
                            &place,
                            "--no-audit",
                            "--no-fund",
                            "--no-update-notifier",
                            &what,
                        ];
                        on.block_on(does("npm", &args)).map_err(why)?;
                        Ok(stage.join(if cfg!(windows) { "node_modules" } else { "lib/node_modules" }).join(it.name()))
                    };
                    let works = |made: &Path| {
                        Package::program(made, &name)
                            .and_then(Program::of)
                            .is_some_and(|it| on.block_on(answers(&it, &version)))
                    };
                    it.make(&version, makes, works)
                });
                return made.await.unwrap_or_else(|why| Took::Failed(why.to_string()));
            }
            By::Maker => {
                let env = makers::env(&self.name, &self.folder);
                let env: Vec<_> = env.iter().map(|(name, is)| (*name, &**is)).collect();
                let Some(it) = process::find(&self.file) else {
                    return Took::Failed("It is not there any more.".into());
                };
                let done = it.quietly().tells(&[self.verb()], &std::env::temp_dir(), &env, MAKES).await;
                return done.map_or_else(why, |_| Took::New);
            }
            By::Brew => ("brew", &["fetch", "--cask", &self.name][..]),
            By::Scoop => ("scoop", &["download", &self.name][..]),
        };
        does(by, args).await.map_or_else(why, |()| Took::New)
    }

    /// `keep`: a place for the one before, where the package manager throws it away.
    pub async fn swaps(&self, version: &str, keep: &Path) -> Took {
        let done = match &self.by {
            By::Npm(it) => return it.swap(version),
            By::Brew => {
                let kept = copies(&self.folder.join(&self.has), keep).await;
                if kept.is_err() { kept } else { does("brew", &["upgrade", "--cask", &self.name]).await }
            }
            By::Scoop => does("scoop", &["update", &self.name]).await,
            By::Maker => Ok(()),
        };
        done.map_or_else(why, |()| Took::New)
    }

    /// The one before is there again, and its name leads to it. `keep`: what `swaps` was told.
    pub async fn back(&self, name: &str, keep: &Path) -> Result<(), String> {
        match &self.by {
            By::Npm(it) => it.back().map_err(|e| e.to_string()),
            By::Brew => {
                let there = self.folder.join(&self.has);
                if !there.is_dir() {
                    copies(keep, &there).await?;
                }
                let to = self.folder.ancestors().nth(2).unwrap_or(&self.folder).join("bin").join(name);
                does("ln", &["-sf", &self.file.to_string_lossy(), &to.to_string_lossy()]).await
            }
            By::Scoop => does("scoop", &["reset", &format!("{}@{}", self.name, self.has)]).await,
            By::Maker => {
                let keep = keep.to_owned();
                let done = spawn_blocking(move || before::back(&keep)).await.map_err(|e| e.to_string())?;
                done.map_err(|e| e.to_string())
            }
        }
    }

    /// It was tried in earnest.
    pub fn proven(&self) {
        if let By::Npm(it) = &self.by {
            it.proven();
        }
    }

    /// What a person runs who may do more than Nova, where they see it.
    pub fn command(&self, version: &str) -> String {
        let name = &self.name;
        match self.by {
            By::Npm(_) if cfg!(windows) => {
                format!("Start-Process npm.cmd -Verb RunAs -ArgumentList 'install','--global','{name}@{version}'")
            }
            By::Npm(_) => format!("sudo npm install --global {name}@{version}"),
            By::Brew => format!("brew upgrade --cask {name}"),
            By::Scoop => format!("scoop update {name}"),
            By::Maker => process::typed(&self.file, self.verb()),
        }
    }
}

fn program(name: &str) -> Result<Program, String> {
    process::find(Path::new(name)).ok_or_else(|| format!("There is no {name}."))
}

async fn does(by: &str, args: &[&str]) -> Result<(), String> {
    let done = timeout(MAKES, program(by)?.does(args, &std::env::temp_dir(), &QUIET))
        .await
        .map_err(|_| "It took too long.")?;
    match done.map_err(|why| why.to_string())? {
        (_, Some(0)) => Ok(()),
        (said, _) => Err(said),
    }
}

fn why(said: String) -> Took {
    let has = |all: &[&str]| all.iter().any(|it| said.contains(it));
    if has(&["ENOSPC", "No space left", "not enough space"]) {
        Took::NoRoom
    } else if has(&["not writable", "Permission denied", "Access is denied", "EACCES"]) {
        Took::NoRights
    } else {
        Took::Failed(said)
    }
}

/// Scoop starts everything by a small program, with a file beside it that says where the real one is.
fn shim(file: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(file.with_extension("shim")).ok()?;
    let path = text.lines().find_map(|it| it.strip_prefix("path = "))?.trim().trim_matches('"');
    files::real(path).ok()
}

/// On a Mac the copy is no second one on the disk until one of the two changes.
async fn copies(from: &Path, to: &Path) -> Result<(), String> {
    let _ = fs::remove_dir_all(to);
    fs::create_dir_all(to.parent().unwrap_or(to)).map_err(|e| e.to_string())?;
    does(
        "cp",
        &[if cfg!(target_os = "macos") { "-Rcp" } else { "-Rp" }, &from.to_string_lossy(), &to.to_string_lossy()],
    )
    .await
}

#[test]
fn opencode_upgrades_the_binary_behind_its_npm_wrapper_and_can_recover() {
    let root = tempfile::tempdir().expect("fresh npm root");
    let program = root.path().join("node_modules/@opencode/cli/bin/opencode.exe");
    let way = root.path().join("opencode.cmd");
    let keep = root.path().join("before");
    std::fs::create_dir_all(program.parent().expect("bin")).expect("bin");
    std::fs::write(&way, r#""%dp0%\node_modules/@opencode/cli/bin/opencode.exe" %*"#).expect("wrapper");
    std::fs::write(&program, "first").expect("program");
    let manifest = root.path().join("node_modules/@opencode/cli/package.json");
    let original = r#"{"name":"@opencode/cli","version":"2.6.7"}"#;
    std::fs::write(&manifest, original).expect("manifest");
    let direct = Put::here("opencode", &way).expect("npm wrapper");
    assert!(direct.at_once() && matches!(direct.says(), Some(Says::Maker("opencode"))));
    assert!(direct.command("2.7.0").ends_with(" upgrade"));
    assert_eq!(direct.folder, files::real(&program).expect("original"));
    before::keeps(&way, &direct.folder, &keep).expect("keep");
    std::fs::write(&program, "second").expect("upgrade");
    let saved = Put::again("opencode", &program, &keep).expect("saved");
    assert!(saved.at_once());
    before::back(&keep).expect("restore");
    assert_eq!(std::fs::read(&program).expect("version"), b"first");
    // npm may have removed the package and its launcher when the upgrade was interrupted.
    std::fs::remove_file(&program).expect("removed binary");
    std::fs::remove_file(&way).expect("removed launcher");
    std::fs::remove_file(&manifest).expect("removed package");
    let saved = Put::again("opencode", &way, &keep).expect("repair after a restart");
    assert!(saved.at_once());
    before::back(&keep).expect("restore after interruption");
    let found = Put::here("opencode", &way).expect("the original command still works");
    assert_eq!(found.folder, direct.folder);
    assert_eq!(std::fs::read(&found.folder).expect("original program"), b"first");
    assert_eq!(std::fs::read_to_string(&manifest).expect("manifest"), original);
    let other = root.path().join("opencode.exe");
    std::fs::write(&other, "unknown").expect("manual");
    assert!(Put::here("opencode", &other).is_none());
}
