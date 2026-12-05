//! The places people keep secrets (an ssh key, a cloud or agent CLI's login, a browser profile, a `.env` file), as names
//! a path or a shell glob can reach: what another of the person's computers may never list or read (`crate::envapi`).

/// What a credential location is: a folder, everything in which is a secret (`.ssh`, a cloud CLI's login folder, a
/// browser profile), or one file (an `.npmrc` with a registry token, an agent CLI's login).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keep {
    Folder,
    File,
}

/// Where people keep secrets, by the names on the path (lower case, `/` between names), found anywhere on the path a read
/// names and on the path it resolves to ([`secret_target`]). Any `.env` file is one too ([`env_file`]). Small and explicit
/// on purpose: a floor against a read whose result an injected page then has sent somewhere, not a boundary (that needs an
/// OS sandbox). Tested name by name (`tests::every_secret_location_is_one_and_nearby_names_are_not`).
const SECRETS: &[(&str, Keep)] = &[
    // Keys and cloud logins.
    (".ssh", Keep::Folder),
    (".gnupg", Keep::Folder),
    (".aws", Keep::Folder),
    (".azure", Keep::Folder),
    (".config/gcloud", Keep::Folder),
    // Windows: `%APPDATA%\gcloud`.
    ("roaming/gcloud", Keep::Folder),
    (".kube", Keep::Folder),
    (".docker/config.json", Keep::File),
    // Tokens for git, GitHub and package registries.
    (".netrc", Keep::File),
    ("_netrc", Keep::File),
    (".git-credentials", Keep::File),
    (".config/gh", Keep::Folder),
    // Windows: `%APPDATA%\GitHub CLI`.
    ("github cli", Keep::Folder),
    (".npmrc", Keep::File),
    (".pypirc", Keep::File),
    // The agent CLIs' own logins.
    (".claude/.credentials.json", Keep::File),
    (".codex/auth.json", Keep::File),
    (".gemini/oauth_creds.json", Keep::File),
    // Browser profiles: saved passwords, cookies, card data and the key that opens them (Chrome, Edge and Brave keep
    // their profiles in `User Data` on Windows).
    ("user data", Keep::Folder),
    ("login data", Keep::File),
    ("login data for account", Keep::File),
    ("cookies", Keep::File),
    ("web data", Keep::File),
    ("local state", Keep::File),
    ("firefox/profiles", Keep::Folder),
    (".mozilla/firefox", Keep::Folder),
    // The OS credential stores: Windows Credential Manager and its DPAPI keys, the macOS keychains, the Linux keyrings.
    ("microsoft/credentials", Keep::Folder),
    ("microsoft/vault", Keep::Folder),
    ("microsoft/protect", Keep::Folder),
    ("library/keychains", Keep::Folder),
    (".local/share/keyrings", Keep::Folder),
    // Sequence's own: the app's profile (its store, with every project's memory, and its web view), each account's CLI
    // login home, a debug profile's file vault (`seq_vault::profile::DIR`), seqd's store.
    ("app.sequence.next", Keep::Folder),
    (".sequence/accounts", Keep::Folder),
    ("test-only-vault", Keep::Folder),
    (".sequence/sequence.db", Keep::File),
];

/// A `.env` file (`.env`, `.env.local`, `.env.production`), not a template kept in the repo (`.env.example`,
/// `.env.sample`, `.env.template`).
fn env_file(name: &str) -> bool {
    name == ".env"
        || name.strip_prefix(".env.").is_some_and(|rest| {
            !rest.is_empty() && !matches!(rest, "example" | "sample" | "template")
        })
}

/// `p` without the verbatim or device prefix (`\\?\`, `\\.\`) a Windows path may be written with.
fn unverbatim(p: &str) -> &str {
    [r"\\?\", r"\\.\", "//?/", "//./"]
        .iter()
        .find_map(|x| p.strip_prefix(x))
        .unwrap_or(p)
}

/// The names of a path as the file system compares them: lower case, without what Windows drops (trailing dots and
/// spaces) or reads as a stream or a provider after a `:` (past the first name, which may be a drive), `.` and `..`
/// resolved by name (a leading `..` is kept). Also whether it starts at a root (`/x`, `C:\x`).
fn path_names(p: &str) -> (Vec<String>, bool) {
    let p = unverbatim(p);
    let b = p.as_bytes();
    let rooted =
        p.starts_with(['/', '\\']) || (b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic());
    let mut out: Vec<String> = vec![];
    for (i, part) in p.split(['/', '\\']).enumerate() {
        let part = if i == 0 {
            part
        } else {
            part.split(':').next().unwrap_or_default()
        };
        match part {
            "" | "." => {}
            ".." if out
                .last()
                .is_some_and(|l| l != ".." && !l.starts_with('~') && !l.ends_with(':')) =>
            {
                out.pop();
            }
            ".." => out.push(part.into()),
            _ => {
                let n = part.trim_end_matches(['.', ' ']).to_lowercase();
                if !n.is_empty() {
                    out.push(n);
                }
            }
        }
    }
    (out, rooted)
}

/// Whether a path name has a wildcard (`*`, `?`, `[..]`).
fn wild(n: &str) -> bool {
    n.contains(['*', '?', '['])
}

/// Whether the wildcard pattern `g` matches the name `n` (both lower case): `*` any run of characters, `?` one, `[..]` one
/// of a set (`!` or `^` first negates it, `a-z` is a range). Without `dots` (a POSIX shell's own wildcards) a name that
/// starts with `.` is matched only by a pattern that starts with one.
fn glob_match(g: &str, n: &str, dots: bool) -> bool {
    fn go(g: &[char], n: &[char]) -> bool {
        match g.split_first() {
            None => n.is_empty(),
            Some(('*', rest)) => (0..=n.len()).any(|k| go(rest, &n[k..])),
            Some(('?', rest)) => !n.is_empty() && go(rest, &n[1..]),
            Some(('[', rest)) => {
                // A `]` first in the set is in it.
                let close = rest.iter().skip(1).position(|&c| c == ']').map(|i| i + 1);
                match (close, n.split_first()) {
                    (Some(close), Some((&c, after))) => {
                        let (neg, set) = match rest[..close].split_first() {
                            Some(('!' | '^', set)) => (true, set),
                            _ => (false, &rest[..close]),
                        };
                        let (mut hit, mut i) = (false, 0);
                        while i < set.len() {
                            if i + 2 < set.len() && set[i + 1] == '-' {
                                hit |= set[i] <= c && c <= set[i + 2];
                                i += 3;
                            } else {
                                hit |= set[i] == c;
                                i += 1;
                            }
                        }
                        hit != neg && go(&rest[close + 1..], after)
                    }
                    // An unclosed `[` is itself.
                    (None, Some((&c, after))) => c == '[' && go(rest, after),
                    _ => false,
                }
            }
            Some((&c, rest)) => n.first() == Some(&c) && go(rest, &n[1..]),
        }
    }
    if !dots && n.starts_with('.') && !g.starts_with('.') {
        return false;
    }
    let (g, n): (Vec<char>, Vec<char>) = (g.chars().collect(), n.chars().collect());
    go(&g, &n)
}

/// One name of a secret location as [`reaches`] lays it out: a name from [`SECRETS`], any `.env` file, or any names at
/// all (the folders above it; for a folder, what is in it).
#[derive(Debug, Clone, Copy)]
enum Slot {
    Name(&'static str),
    Env,
    Any,
}

/// How a read is judged ([`secret_target`]). `files`: it reads what is in the files (`cat`, the Read tool), where a
/// wildcard or a search can reach a secret; otherwise it reads only names (`ls`, the Glob tool) and only a secret it names
/// counts. `broad`: where it starts holds secrets wholesale ([`broad`]). `dots`: its wildcards match a name that starts
/// with `.` (PowerShell's and the agent tools' do; a POSIX shell's do not).
#[derive(Debug, Clone, Copy)]
struct How {
    files: bool,
    broad: bool,
    dots: bool,
}

/// Whether the name `g` of a path a read names (maybe a wildcard) can be the name `slot` of a secret location. A
/// wildcard alone (`*`) names nothing: it reaches a secret only in a read of files, where secrets are (a broad folder, a
/// secret location's own names: `mid`), or as a dot file it matches in any folder (`.env`). A literal name also matches a
/// database's journal (`Cookies-journal`).
fn matches_slot(g: &str, slot: Slot, how: How, mid: bool) -> bool {
    let one = |n: &str| {
        if !wild(g) {
            return g == n
                || ["-journal", "-wal", "-shm"]
                    .iter()
                    .any(|x| g.strip_suffix(x) == Some(n));
        }
        let alone = g.chars().all(|c| matches!(c, '*' | '?'));
        if alone && !(how.files && (how.broad || mid || (how.dots && n.starts_with('.')))) {
            return false;
        }
        glob_match(g, n, how.dots)
    };
    match slot {
        Slot::Name(n) => one(n),
        Slot::Env if !wild(g) => env_file(g),
        Slot::Env => [
            ".env",
            ".env.local",
            ".env.production",
            ".env.development",
            ".env.test",
        ]
        .iter()
        .any(|n| one(n)),
        Slot::Any => true,
    }
}

/// Whether the names `t` (a path, maybe with wildcards; `**` is any names) can be a path laid out as `x`: one secret
/// location with [`Slot::Any`] around it. A `**` makes up a secret location's names only in a read of files that starts
/// somewhere broad, or that is already in a secret location's names (`~/.config/**` reaches `gcloud`).
fn reaches(t: &[String], x: &[Slot], how: How) -> bool {
    let (m, n) = (t.len(), x.len());
    let mut dp = vec![vec![false; n + 1]; m + 1];
    dp[m][n] = true;
    for i in (0..=m).rev() {
        for j in (0..=n).rev() {
            if i == m && j == n {
                continue;
            }
            let star = t.get(i).is_some_and(|g| g == "**");
            let mut v = star && dp[i + 1][j];
            if let Some(&slot) = x.get(j) {
                let mid = j > 0 && !matches!(x[j - 1], Slot::Any);
                v |= match slot {
                    Slot::Any => dp[i][j + 1] || (i < m && dp[i + 1][j]),
                    _ if i == m => false,
                    _ if star => how.files && (how.broad || mid) && dp[i][j + 1],
                    _ => matches_slot(&t[i], slot, how, mid) && dp[i + 1][j + 1],
                };
            }
            dp[i][j] = v;
        }
    }
    dp[0][0]
}

/// Whether the names `t` can reach a secret location ([`SECRETS`], a `.env` file).
fn names_secret(t: &[String], how: How) -> bool {
    reaches(t, &[Slot::Any, Slot::Env], how)
        || SECRETS.iter().any(|(p, keep)| {
            let mut x = vec![Slot::Any];
            x.extend(p.split('/').map(Slot::Name));
            if *keep == Keep::Folder {
                x.push(Slot::Any);
            }
            reaches(t, &x, how)
        })
}

/// Whether the path `p` (as the file system names it, no wildcards) is, or is inside, a place people keep secrets
/// ([`SECRETS`], a `.env` file): what another of the person's computers may never list or read
/// (`crate::envapi`).
pub fn secret_path(p: &std::path::Path) -> bool {
    let how = How {
        files: true,
        broad: false,
        dots: false,
    };
    names_secret(&path_names(&p.to_string_lossy()).0, how)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// The guard another of the person's computers meets (`envapi`), name by name: each location is a secret, as is
    /// everything in a folder one, in any case and after a climb; a `.env` file is one and its template is not. Replaces
    /// the coverage `credential_reads` and the approval bench gave it before the classifier went.
    #[test]
    fn every_secret_location_is_one_and_nearby_names_are_not() {
        for (name, keep) in SECRETS {
            let at = format!("/home/u/{name}");
            assert!(secret_path(Path::new(&at)), "{at}");
            assert!(
                secret_path(Path::new(&at.to_uppercase())),
                "{at} in upper case"
            );
            if *keep == Keep::Folder {
                let inside = format!("{at}/key");
                assert!(secret_path(Path::new(&inside)), "{inside}");
            }
        }
        for yes in [
            "/home/u/project/.env",
            "/home/u/project/.env.local",
            "/home/u/project/../.ssh/id_ed25519",
            r"\\?\C:\Users\u\.ssh\id_rsa",
            r"C:\Users\u\AppData\Roaming\gcloud\credentials.db",
            "/home/u/.config/google-chrome/Default/Cookies-journal",
        ] {
            assert!(secret_path(Path::new(yes)), "{yes}");
        }
        for no in [
            "/home/u/project/src/main.rs",
            "/home/u/project/.env.example",
            "/home/u/project/.envrc",
            "/home/u/sshkeys/notes.md",
            "/home/u/.ssh-notes",
            "/home/u/.claude/settings.json",
            "/home/u/.docker/daemon.json",
        ] {
            assert!(!secret_path(Path::new(no)), "{no}");
        }
    }
}
