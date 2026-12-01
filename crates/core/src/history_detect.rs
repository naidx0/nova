//! Which local agents keep past sessions on this computer (GAPS 602, detect only): every known agent's history folder
//! is listed by directory entry and size alone - never a file's contents, a link, or a name a credential may carry
//! (auth*, credentials*, token*, *.key, oauth*, .env, a keychain folder). `importable` is true only for the agents
//! `history_import` reads today (Claude Code, Codex); the rest wait on a reader.
use crate::history_import::session_files;
use crate::setup_import::Source;
use serde::Serialize;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The byte walk stops for good after this many entries or this long, and the source says so (`capped`).
pub const ENTRIES_MAX: u64 = 200_000;
pub const WALK_BUDGET: Duration = Duration::from_secs(2);

/// One agent's history folder as detection found it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HistorySource {
    pub id: &'static str,
    pub label: &'static str,
    /// At least one of its folders is a real directory (a link does not count).
    pub found: bool,
    /// The bytes under its folders the walk counted - a lower bound when `capped`.
    pub bytes: u64,
    /// The count of session files (Claude Code, Codex only - they have a reader).
    pub sessions: Option<u32>,
    /// `history_import` can bring these sessions in today.
    pub importable: bool,
    /// The walk stopped at [`ENTRIES_MAX`] entries or [`WALK_BUDGET`]: `bytes` counted less than there is.
    pub capped: bool,
}

/// Every local agent's history folders under `home`, in the order a list shows them.
pub fn sources(home: &Path) -> Vec<HistorySource> {
    detect(home, ENTRIES_MAX, WALK_BUDGET)
}

/// A known agent and the folders under `home` it keeps session history in.
struct Probe {
    id: &'static str,
    label: &'static str,
    dirs: &'static [&'static str],
    /// The `history_import` source whose session files sit one level under `dirs[0]`'s parent, when a reader exists.
    sessions: Option<Source>,
}

const PROBES: &[Probe] = &[
    Probe {
        id: "claude",
        label: "Claude Code",
        dirs: &[".claude/projects"],
        sessions: Some(Source::Claude),
    },
    Probe {
        id: "codex",
        label: "Codex",
        dirs: &[".codex/sessions"],
        sessions: Some(Source::Codex),
    },
    Probe {
        id: "cursor",
        label: "Cursor",
        dirs: &[
            ".cursor/projects",
            ".cursor/chats",
            "Library/Application Support/Cursor/User/workspaceStorage",
        ],
        sessions: None,
    },
    Probe {
        id: "hermes",
        label: "Hermes",
        dirs: &[".hermes"],
        sessions: None,
    },
    Probe {
        id: "devin",
        label: "Devin",
        dirs: &["Library/Application Support/Devin", ".devin"],
        sessions: None,
    },
    Probe {
        id: "gemini",
        label: "Gemini CLI",
        dirs: &[".gemini/tmp"],
        sessions: None,
    },
    Probe {
        id: "opencode",
        label: "OpenCode",
        dirs: &[".local/share/opencode"],
        sessions: None,
    },
    Probe {
        id: "grok",
        label: "Grok Build",
        dirs: &[".grok"],
        sessions: None,
    },
    Probe {
        id: "t3code",
        label: "T3 Code",
        dirs: &[".t3code", "Library/Application Support/t3code"],
        sessions: None,
    },
    Probe {
        id: "windsurf",
        label: "Windsurf",
        dirs: &[".codeium", "Library/Application Support/Windsurf"],
        sessions: None,
    },
    Probe {
        id: "aider",
        label: "Aider",
        dirs: &[".aider"],
        sessions: None,
    },
];

fn detect(home: &Path, entries_max: u64, span: Duration) -> Vec<HistorySource> {
    let mut budget = Budget {
        left: entries_max,
        until: Instant::now() + span,
    };
    PROBES.iter().map(|p| p.scan(home, &mut budget)).collect()
}

/// What is left of the walk's budget: one entry per `take`.
struct Budget {
    left: u64,
    until: Instant,
}

impl Budget {
    fn take(&mut self) -> bool {
        if self.left == 0 || Instant::now() >= self.until {
            return false;
        }
        self.left -= 1;
        true
    }
}

impl Probe {
    fn scan(&self, home: &Path, budget: &mut Budget) -> HistorySource {
        let dirs: Vec<PathBuf> = self.dirs.iter().map(|d| home.join(d)).collect();
        let found = dirs.iter().any(|d| real_dir(d));
        let (bytes, capped) = if found {
            walk(&dirs, budget)
        } else {
            (0, false)
        };
        // The session folder's parent is the agent's config root: .claude/projects -> .claude.
        let sessions = self
            .sessions
            .filter(|_| found)
            .map(|source| session_files(source, dirs[0].parent().unwrap_or(home)).len() as u32);
        HistorySource {
            id: self.id,
            label: self.label,
            found,
            bytes,
            sessions,
            importable: self.sessions.is_some(),
            capped,
        }
    }
}

/// A real directory, not a link and not a missing path.
fn real_dir(d: &Path) -> bool {
    d.symlink_metadata().map(|m| m.is_dir()).unwrap_or(false)
}

/// The sum of file sizes under `dirs`; `true` when the budget ran out before every entry was seen.
fn walk(dirs: &[PathBuf], budget: &mut Budget) -> (u64, bool) {
    let mut bytes = 0u64;
    let mut stack: Vec<PathBuf> = dirs.iter().filter(|d| real_dir(d)).cloned().collect();
    while let Some(dir) = stack.pop() {
        let Ok(read) = dir.read_dir() else { continue };
        let mut entries = read.flatten().collect::<Vec<_>>();
        crate::sort::by_key(&mut entries, |e| e.file_name());
        for e in entries {
            if !budget.take() {
                return (bytes, true);
            }
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                if !keychain_dir(&e.file_name()) {
                    stack.push(e.path());
                }
                continue;
            }
            if kind.is_file() && !credential_name(&e.file_name()) {
                bytes = bytes.saturating_add(e.metadata().map(|m| m.len()).unwrap_or(0));
            }
        }
    }
    (bytes, false)
}

/// A name a credential may carry, refused on the name alone - the file is never opened or counted.
fn credential_name(name: &OsStr) -> bool {
    let lower = name.to_string_lossy().to_lowercase();
    lower.starts_with("auth")
        || lower.starts_with("credentials")
        || lower.starts_with("token")
        || lower.starts_with("oauth")
        || lower.starts_with(".env")
        || lower.ends_with(".key")
}

/// A folder a credential store may live in, never descended into.
fn keychain_dir(name: &OsStr) -> bool {
    let lower = name.to_string_lossy().to_lowercase();
    lower.contains("keychain") || lower.contains("keyring")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix(&format!("seq-history-detect-{tag}-"))
            .tempdir()
            .unwrap()
    }

    fn put(root: &Path, rel: &str, text: &str) -> PathBuf {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        p
    }

    fn by_id<'a>(v: &'a [HistorySource], id: &str) -> &'a HistorySource {
        v.iter()
            .find(|s| s.id == id)
            .unwrap_or_else(|| panic!("no source {id}"))
    }

    const CLAUDE_ID: &str = "0b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f";
    const CODEX_ID: &str = "5f0c9a1e-2b3c-4d5e-8f90-1a2b3c4d5e6f";

    #[test]
    fn lists_every_known_source_with_found_false_when_absent() {
        let home = temp("absent");
        let got = sources(home.path());
        assert_eq!(
            got.iter().map(|s| s.id).collect::<Vec<_>>(),
            [
                "claude", "codex", "cursor", "hermes", "devin", "gemini", "opencode", "grok",
                "t3code", "windsurf", "aider"
            ]
        );
        for s in &got {
            assert!(!s.found, "{}", s.id);
            assert_eq!(
                (s.bytes, s.sessions, s.capped),
                (0, None, false),
                "{}",
                s.id
            );
        }
    }

    #[test]
    fn sizes_and_session_counts_come_from_a_planted_home() {
        let home = temp("planted");
        let a = put(
            home.path(),
            &format!(".claude/projects/-Users-sam-app/{CLAUDE_ID}.jsonl"),
            "one\n",
        );
        let b = put(
            home.path(),
            ".claude/projects/-Users-sam-app/1b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f.jsonl",
            "two!!\n",
        );
        put(
            home.path(),
            &format!(".codex/sessions/2026/03/05/rollout-2026-03-05T09-00-00-{CODEX_ID}.jsonl"),
            "{}\n",
        );
        put(home.path(), ".hermes/notes/a.txt", "xyz");
        put(home.path(), ".cursor/chats/c1/store.db", "0123");
        put(home.path(), ".cursor/projects/p/w.json", "4567");
        put(
            home.path(),
            "Library/Application Support/Cursor/User/workspaceStorage/w/s.json",
            "8",
        );
        let got = sources(home.path());
        let c = by_id(&got, "claude");
        assert!(c.found);
        assert_eq!(
            c.bytes,
            a.metadata().unwrap().len() + b.metadata().unwrap().len()
        );
        assert_eq!(c.sessions, Some(2));
        assert!(c.importable);
        let x = by_id(&got, "codex");
        assert!(x.found && x.importable);
        assert_eq!(x.sessions, Some(1));
        let h = by_id(&got, "hermes");
        assert!(h.found && !h.importable);
        assert_eq!((h.bytes, h.sessions), (3, None));
        let cur = by_id(&got, "cursor");
        assert!(cur.found);
        assert_eq!(cur.bytes, 4 + 4 + 1);
        let g = by_id(&got, "gemini");
        assert!(!g.found);
    }

    #[cfg(unix)]
    #[test]
    fn credential_files_are_never_opened() {
        use std::os::unix::fs::PermissionsExt;
        let home = temp("creds");
        let cred = put(home.path(), ".hermes/auth.json", "CRED-SENTINEL");
        std::fs::set_permissions(&cred, std::fs::Permissions::from_mode(0o000)).unwrap();
        put(home.path(), ".hermes/credentials.json", "x");
        put(home.path(), ".hermes/oauth_creds.json", "x");
        put(home.path(), ".hermes/.env", "SECRET=1");
        put(home.path(), ".hermes/signing.key", "x");
        put(home.path(), ".hermes/plain.txt", "plain-bytes");
        let got = sources(home.path());
        let h = by_id(&got, "hermes");
        assert!(h.found);
        assert_eq!(h.bytes, 11, "{h:?}");
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_not_followed() {
        let home = temp("links");
        let outside = home.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("big.txt"), "0123456789").unwrap();
        std::os::unix::fs::symlink(&outside, home.path().join(".hermes")).unwrap();
        let real = put(
            home.path(),
            &format!(".codex/sessions/2026/03/05/rollout-2026-03-05T09-00-00-{CODEX_ID}.jsonl"),
            "{}\n",
        );
        std::os::unix::fs::symlink(
            outside.join("big.txt"),
            home.path()
                .join(".codex/sessions/2026/03/05/rollout-2026-03-05T10-00-00-5f0c9a1e-2b3c-4d5e-8f90-1a2b3c4d5e6f.jsonl"),
        )
        .unwrap();
        let got = sources(home.path());
        assert!(!by_id(&got, "hermes").found);
        let codex = by_id(&got, "codex");
        assert!(codex.found);
        assert_eq!(codex.bytes, real.metadata().unwrap().len());
        assert_eq!(codex.sessions, Some(1));
    }

    #[test]
    fn the_walk_is_capped() {
        let home = temp("capped");
        for i in 0..6 {
            put(home.path(), &format!(".hermes/{i}.txt"), "x");
        }
        put(home.path(), ".aider/big.txt", "aaaa");
        let got = detect(home.path(), 3, Duration::from_secs(60));
        let h = by_id(&got, "hermes");
        assert!(h.found && h.capped);
        assert_eq!(h.bytes, 3, "{h:?}");
        let a = by_id(&got, "aider");
        assert!(a.found && a.capped && a.bytes == 0, "{a:?}");
    }

    /// An agent the registry knows is named as the registry names it, so history import reads the same name as
    /// Settings and first run (the `grok` CLI is Grok Build; Grok alone is xAI's model and plan).
    #[test]
    fn a_registry_agent_is_named_as_the_registry_names_it() {
        for p in PROBES {
            if let Some(r) = crate::providers::registry().provider(p.id) {
                assert_eq!(p.label, r.name, "{}", p.id);
            }
        }
    }

    #[test]
    fn only_claude_and_codex_are_importable() {
        let home = temp("importable");
        let got = sources(home.path());
        assert_eq!(got.len(), PROBES.len());
        for s in &got {
            assert_eq!(s.importable, matches!(s.id, "claude" | "codex"), "{}", s.id);
        }
    }
}
