//! The installers of the makers themselves. Each has a word to become newer, and its maker says at an address of its
//! own which version there is. A program that came another way is not taken for one of these: its word could put a second one
//! beside it.

use serde_json::Value;
use std::{fs, path::Path};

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

const MAKERS: [Maker; 7] = [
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
    // OpenCode decides how to upgrade its npm, Homebrew and script installs.
    Maker {
        agent: "opencode",
        news: "https://registry.npmjs.org/@opencode%2fcli/latest",
        says: &["version"],
        below: &["/cellar/opencode/", "/cellar/opencode-v2/"],
        ends: &[
            "/node_modules/@opencode/cli/bin/opencode.exe",
            "/node_modules/@opencode/cli/bin/opencode",
            "/.opencode/bin/opencode",
            "/.opencode/bin/opencode.exe",
        ],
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
    let about = crate::process::home_of(None, "CLAUDE_CONFIG_DIR", ".claude")
        .and_then(|it| fs::read(it.join("settings.json")).ok());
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
    crate::updates::is_version(&version).then_some(version)
}

/// Codex finds what it has by its own folder, which need not be the one that the person's sign-in is in.
pub fn env(agent: &str, file: &Path) -> Vec<(&'static str, String)> {
    let path = file.to_string_lossy();
    let at = path.replace('\\', "/").find("/packages/standalone/").filter(|_| agent == "codex");
    let own = at.map(|at| ("CODEX_HOME", path[..at].to_owned()));
    own.into_iter().chain((agent == "codex").then(|| ("CODEX_NON_INTERACTIVE", "1".to_owned()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opencode_comes_from_its_own_package_formula_or_script() {
        assert_eq!(news("opencode", None).as_deref(), Some("https://registry.npmjs.org/@opencode%2fcli/latest"));
        let version_of = |body: &str| version("opencode", body.as_bytes());
        assert_eq!(version_of(r#"{"name":"@opencode/cli","version":"2.7.0"}"#).as_deref(), Some("2.7.0"));
        assert_eq!(version_of(r#"{"version":"next"}"#), None);
        for path in [
            "/Users/me/.opencode/bin/opencode",
            "/opt/homebrew/Cellar/opencode/2.7.0/bin/opencode",
            "/usr/local/Cellar/opencode-v2/2.7.0/bin/opencode",
            "/opt/node/lib/node_modules/@opencode/cli/bin/opencode",
            r"C:\Users\Me\AppData\Roaming\npm\node_modules\@opencode\cli\bin\opencode.exe",
            r"C:\Users\Me\.opencode\bin\opencode.exe",
        ] {
            assert!(put_it("opencode", Path::new(path)), "{path}");
        }
        for path in [
            "/usr/local/bin/opencode",
            "/other/.opencode/bin/other",
            "/lib/node_modules/@other/cli/bin/opencode",
            "/lib/node_modules/opencode-ai/bin/opencode",
            "/opt/homebrew/Cellar/opencode-other/2.7.0/bin/opencode",
        ] {
            assert!(!put_it("opencode", Path::new(path)), "{path}");
        }
    }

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
}
