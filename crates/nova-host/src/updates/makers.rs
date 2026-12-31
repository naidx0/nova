//! Programs that the installer of their own maker put there. Each has a word to become newer, `update`, and its maker says at
//! an address of its own which version there is. So Nova asks there, lets the program do it, and keeps what was there until
//! the new one has answered. A program that came another way is not taken for one of these: its word could put a second one
//! beside it.

use nova_agents::process;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// By its name in Nova. Each installer is in `nova_desk::known`, and these addresses stand in it.
struct Maker {
    agent: &'static str,
    news: &'static str,
    /// Where the version stands in the answer. Nothing: it is all of the answer.
    says: &'static [&'static str],
    /// Its installer puts it below one of these, or ends its path so.
    below: &'static [&'static str],
    ends: &'static [&'static str],
}

const MAKERS: [Maker; 6] = [
    Maker {
        agent: "claude",
        news: "https://downloads.claude.ai/claude-code-releases/latest",
        says: &[],
        below: &["/.local/share/claude/versions/"],
        ends: &["/.local/bin/claude.exe"],
    },
    Maker {
        agent: "codex",
        news: "https://releases.openai.com/codex/channels/latest",
        says: &["tag_name"],
        below: &["/packages/standalone/"],
        ends: &["/programs/openai/codex/bin/codex.exe"],
    },
    Maker {
        agent: "antigravity",
        news: "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/{system}.json",
        says: &["version"],
        below: &[],
        ends: &["/.local/bin/agy", "/agy/bin/agy.exe"],
    },
    Maker {
        agent: "grok",
        news: "https://x.ai/cli/unified/latest",
        says: &[],
        below: &["/.grok/downloads/", "/.grok/bin/"],
        ends: &[],
    },
    Maker {
        agent: "devin",
        news: "https://static.devin.ai/cli/current/manifest.json",
        says: &["version"],
        below: &["/devin/cli/_versions/"],
        ends: &["/devin/cli/bin/devin.exe"],
    },
    Maker {
        agent: "omp",
        news: "https://build.stencil.so/api/products/omp/latest/{system}?channel=stable",
        says: &["build", "version"],
        below: &[],
        ends: &["/.local/bin/omp", "/omp/omp.exe"],
    },
];

fn maker(agent: &str) -> Option<&'static Maker> {
    MAKERS.iter().find(|it| it.agent == agent)
}

/// `file`: with all links on the way to it followed.
pub fn put_it(agent: &str, file: &Path) -> bool {
    let path = nova_model::files::bare(file).to_string_lossy().replace('\\', "/").to_lowercase();
    maker(agent)
        .is_some_and(|it| it.below.iter().any(|b| path.contains(b)) || it.ends.iter().any(|end| path.ends_with(end)))
}

/// Its page for this computer. `instead`: where a test has the pages of all makers.
pub fn news(agent: &str, instead: Option<&str>) -> Option<String> {
    let it = maker(agent)?;
    if let Some(instead) = instead {
        return Some(format!("{instead}/makers/{agent}"));
    }
    let arm = cfg!(target_arch = "aarch64");
    let system = match std::env::consts::OS {
        it @ ("linux" | "windows") => it,
        _ if agent == "omp" => "macos",
        _ => "darwin",
    };
    let system = match agent {
        "omp" => format!("{system}-{}", if arm { "arm64" } else { "x86_64" }),
        _ => format!("{system}_{}", if arm { "arm64" } else { "amd64" }),
    };
    let slow = agent == "claude" && takes_the_slow_one();
    Some(if slow { it.news.replace("/latest", "/stable") } else { it.news.replace("{system}", &system) })
}

/// Claude Code has a word of the person about which of its two versions they want. Its `update` heeds it.
fn takes_the_slow_one() -> bool {
    let about =
        process::home_of(None, "CLAUDE_CONFIG_DIR", ".claude").and_then(|it| fs::read(it.join("settings.json")).ok());
    let about = about.and_then(|it| serde_json::from_slice::<Value>(&it).ok());
    about.is_some_and(|it| it["autoUpdatesChannel"] == "stable")
}

/// The version in what that page said. Nothing: it says something else than it used to, and then nobody knows.
pub fn version(agent: &str, said: &[u8]) -> Option<String> {
    let says = maker(agent)?.says;
    let version = if says.is_empty() {
        String::from_utf8_lossy(said).trim().to_owned()
    } else {
        let said: Value = serde_json::from_slice(said).ok()?;
        says.iter().fold(&said, |at, key| &at[*key]).as_str()?.trim_start_matches("rust-v").to_owned()
    };
    nova_agents::updates::is_version(&version).then_some(version)
}

/// Codex finds what it has by its own folder, which need not be the one that the person's sign-in is in.
pub fn env(agent: &str, file: &Path) -> Vec<(&'static str, String)> {
    let path = file.to_string_lossy();
    let at = path.replace('\\', "/").find("/packages/standalone/").filter(|_| agent == "codex");
    let own = at.map(|at| ("CODEX_HOME", path[..at].to_owned()));
    own.into_iter().chain((agent == "codex").then(|| ("CODEX_NON_INTERACTIVE", "1".to_owned()))).collect()
}

const NOTE: &str = "before.json";
const COPY: &str = "program";

/// How it was before its maker's own word changed it.
#[derive(Serialize, Deserialize)]
struct Before {
    /// Each link on the way to it, and where it led.
    links: Vec<(PathBuf, PathBuf)>,
    file: PathBuf,
    is: Is,
}

/// By that one sees whether a file is still the same.
type Is = (u64, Option<SystemTime>);

fn is(file: &Path) -> io::Result<Is> {
    let about = fs::metadata(file)?;
    Ok((about.len(), about.modified().ok()))
}

/// The links on the way to this file, the folders among them too.
fn links(way: &Path) -> Vec<(PathBuf, PathBuf)> {
    let (mut all, mut way) = (vec![], way.to_owned());
    // More than the systems themselves follow.
    for _ in 0..64 {
        let parts: Vec<_> = way.ancestors().map(Path::to_owned).collect();
        let Some((link, to)) = parts.into_iter().rev().find_map(|it| Some((it.clone(), fs::read_link(&it).ok()?)))
        else {
            break;
        };
        let rest = way.strip_prefix(&link).map(Path::to_owned).unwrap_or_default();
        let led = link.parent().unwrap_or(&link).join(&to);
        way = if rest.as_os_str().is_empty() { led } else { led.join(rest) };
        all.push((link, to));
    }
    all
}

fn beside(file: &Path, end: &str) -> PathBuf {
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(end);
    file.with_file_name(name)
}

const BACK: &str = ".nova-back";
const BAD: &str = ".nova-bad";

/// Remembers how it is, with a copy of the program itself. On a Mac that copy is no second one on the disk.
pub fn keeps(way: &Path, file: &Path, keep: &Path) -> io::Result<()> {
    let _ = fs::remove_dir_all(keep);
    // One that did not work, and that somebody still ran when it went.
    let _ = fs::remove_file(beside(file, BAD));
    fs::create_dir_all(keep)?;
    fs::copy(file, keep.join(COPY))?;
    let before = Before { links: links(way), file: file.into(), is: is(file)? };
    // Without this note there is nothing to go back to, so it comes last.
    fs::write(keep.join(NOTE), serde_json::to_vec(&before)?)
}

pub fn has_kept(keep: &Path) -> bool {
    keep.join(NOTE).is_file()
}

/// It is again as `keeps` found it.
pub fn back(keep: &Path) -> io::Result<()> {
    let before: Before = serde_json::from_slice(&fs::read(keep.join(NOTE))?)?;
    if is(&before.file).ok() != Some(before.is) {
        let (new, bad) = (beside(&before.file, BACK), beside(&before.file, BAD));
        fs::create_dir_all(before.file.parent().unwrap_or(&before.file))?;
        fs::copy(keep.join(COPY), &new)?;
        // Windows lets nobody write over a program that runs, but it can have another name.
        let moved = before.file.exists() && fs::rename(&before.file, &bad).is_ok();
        if let Err(why) = fs::rename(&new, &before.file) {
            if moved {
                fs::rename(&bad, &before.file)?;
            }
            return Err(why);
        }
        let _ = fs::remove_file(&bad);
    }
    for (link, to) in &before.links {
        if fs::read_link(link).ok().as_ref() != Some(to) {
            leads(link, to)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn leads(link: &Path, to: &Path) -> io::Result<()> {
    let new = beside(link, BACK);
    let _ = fs::remove_file(&new);
    std::os::unix::fs::symlink(to, &new)?;
    fs::rename(&new, link)
}

/// A folder there leads to another one without the rights that a link needs, but only the shell can make one that does.
#[cfg(windows)]
fn leads(link: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    // It may be said as seen from the folder of the link.
    let led = link.parent().unwrap_or(link).join(to);
    if !led.is_dir() {
        let _ = fs::remove_file(link);
        return std::os::windows::fs::symlink_file(to, link);
    }
    let _ = fs::remove_dir(link);
    let mut command = std::process::Command::new("cmd");
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let [link, led] = [link, &led].map(|it| nova_model::files::bare(it).display().to_string());
    // Within quotes: a name can have a `&` in it, and that ends a command there.
    command.raw_arg(format!("/d /c mklink /J \"{link}\" \"{led}\""));
    let done = nova_first::output(&mut command)?;
    if done.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(String::from_utf8_lossy(&done.stderr).into_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As each of them really answers, in short.
    #[test]
    fn each_maker_says_its_newest_version_in_its_own_way() {
        for (agent, said, is) in [
            ("claude", "2.1.358\n", Some("2.1.358")),
            ("codex", r#"{"tag_name": "rust-v0.180.0", "assets": []}"#, Some("0.180.0")),
            ("antigravity", r#"{"version": "1.6.4", "url": "https://example.com/a"}"#, Some("1.6.4")),
            ("grok", "2.0.30", Some("2.0.30")),
            ("devin", r#"{"version":"3000.18.13","platforms":{}}"#, Some("3000.18.13")),
            ("omp", r#"{"build":{"product":"omp","version":"19.8.15"}}"#, Some("19.8.15")),
            ("omp", r#"{"error":"no_build"}"#, None),
            ("codex", r#"{"tag_name": "rust-v0.181.0-alpha.2"}"#, None),
            ("claude", "<html>Sign in to this network</html>", None),
            ("opencode", "1.0.0", None),
        ] {
            assert_eq!(version(agent, said.as_bytes()).as_deref(), is, "{agent}: {said}");
        }
    }

    #[test]
    fn only_what_its_own_installer_put_there_is_told_to_update_itself() {
        for (agent, file, is) in [
            ("claude", "/Users/me/.local/share/claude/versions/2.1.358", true),
            ("claude", r"C:\Users\a\.local\bin\claude.exe", true),
            ("claude", "/opt/homebrew/Caskroom/claude-code/2.1.358/claude", false),
            ("codex", "/Users/me/.codex/packages/standalone/releases/0.180.0-aarch64-apple-darwin/bin/codex", true),
            ("codex", r"C:\Users\a\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe", true),
            ("codex", r"C:\Users\a\AppData\Local\OpenAI\Codex\bin\9e1d\codex.exe", false),
            ("antigravity", "/Users/me/.local/bin/agy", true),
            ("antigravity", r"C:\Users\a\AppData\Local\agy\bin\agy.exe", true),
            ("grok", "/Users/me/.grok/downloads/agent-host-2.0.30-macos-aarch64", true),
            ("devin", "/Users/me/.local/share/devin/cli/_versions/3000.18.13/bin/devin", true),
            ("devin", r"C:\Users\a\AppData\Local\devin\cli\bin\devin.exe", true),
            ("devin", "/Users/me/tools/devin/3000.18.13/devin", false),
            ("omp", "/Users/me/.local/bin/omp", true),
            ("omp", r"C:\Users\a\AppData\Local\omp\omp.exe", true),
            ("omp", "/opt/homebrew/Cellar/omp/19.8.15/bin/omp", false),
            ("omp", "/Users/me/.bun/install/global/node_modules/@oh-my-pi/pi-coding-agent/dist/cli.js", false),
        ] {
            assert_eq!(put_it(agent, Path::new(file)), is, "{agent} at {file}");
        }
    }

    /// In a folder with a name that a shell reads in its own way.
    #[test]
    fn what_was_there_comes_back_with_every_link_that_led_to_it() {
        let home = tempfile::tempdir().unwrap();
        let at = |below: &str| nova_model::files::real(home.path()).unwrap().join("one&two").join(below);
        for version in ["1", "2"] {
            fs::create_dir_all(at(version)).unwrap();
            fs::write(at(version).join("it"), version).unwrap();
        }
        let leads = |link: &str, to: &str| leads(&at(link), Path::new(to)).unwrap();
        leads("current", "1");
        // Windows gives a file a second name of that kind only to an administrator, and a folder to anybody.
        let way = if cfg!(windows) { "current/it" } else { "it" };
        if cfg!(unix) {
            leads("it", "current/it");
        }
        let says = || fs::read_to_string(at(way)).unwrap();
        keeps(&at(way), &at("1/it"), &at("keep")).unwrap();
        // Its maker's own word led to the new one and threw the one before away.
        leads("current", "2");
        fs::remove_dir_all(at("1")).unwrap();
        assert_eq!(says(), "2");
        back(&at("keep")).unwrap();
        assert_eq!(says(), "1");
        let led = if cfg!(windows) { at("1") } else { "1".into() };
        assert_eq!(fs::read_link(at("current")).unwrap(), led);
        back(&at("keep")).unwrap();
        assert_eq!(says(), "1", "and once more changes nothing");
        assert_eq!(fs::read_dir(at("1")).unwrap().count(), 1, "nothing of the way back is left");
    }
}
