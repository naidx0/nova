//! Detect agent CLIs on PATH.
use crate::providers::Registry;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DetectedCli {
    pub kind: String,
    pub name: String,
    pub path: PathBuf,
}

/// Provider id, display name and binary names, in registry order: the rows of the live
/// [`crate::providers::registry`], built-ins and the person's own, read again when an agent is added.
pub static KNOWN: Known = Known;

/// [`KNOWN`]: derefs to the current registry's rows on every use, never a boot-time copy.
pub struct Known;

impl std::ops::Deref for Known {
    type Target = [crate::providers::KnownRow];
    fn deref(&self) -> &Self::Target {
        crate::providers::known_rows()
    }
}

/// A name Windows runs as a program: one ending in .exe, .cmd, .bat or .com, in any case.
pub fn windows_runnable_name(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["exe", "cmd", "bat", "com"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    })
}

pub(crate) fn is_exec(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata()
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file() && windows_runnable_name(p)
    }
}

/// Where to look for program `b`: itself when it is a full path (a local agent's picked program), else `b` in each
/// of `dirs`. On Windows npm drops an extensionless sh script next to the .cmd shim; only .exe and .cmd are runnable
/// there, so the bare name is a Unix-only candidate.
pub fn candidates(b: &str, dirs: &[PathBuf], windows: bool) -> Vec<PathBuf> {
    let full = Path::new(b);
    if full.is_absolute() || (windows && full.has_root()) {
        return vec![full.to_path_buf()];
    }
    dirs.iter()
        .flat_map(|d| {
            if windows {
                vec![d.join(format!("{b}.exe")), d.join(format!("{b}.cmd"))]
            } else {
                vec![d.join(b)]
            }
        })
        .collect()
}

/// Search a PATH-style string for the providers `reg` lists. Separate from `detect` so tests can
/// pass their own registry and PATH.
pub fn detect_in(reg: &Registry, path_var: &str) -> Vec<DetectedCli> {
    let dirs: Vec<PathBuf> = std::env::split_paths(path_var).collect();
    let mut out = vec![];
    for p in &reg.providers {
        let (kind, name) = (p.id.as_str(), p.name.as_str());
        'b: for b in &p.bin {
            for cand in candidates(b, &dirs, cfg!(windows)) {
                if is_exec(&cand) {
                    out.push(DetectedCli {
                        kind: kind.to_string(),
                        name: name.to_string(),
                        path: cand,
                    });
                    break 'b;
                }
            }
        }
    }
    out
}

/// The program the person pointed each provider at (still-open S6, T3 Code's per-provider "Binary path"), by provider
/// id. Set by the shell from the store at boot and on every save; [`detect_on`] tries it before PATH.
static PROGRAMS: std::sync::RwLock<std::collections::BTreeMap<String, PathBuf>> =
    std::sync::RwLock::new(std::collections::BTreeMap::new());

/// Points provider `kind` at `program`, or back at PATH (`None`).
pub fn set_program(kind: &str, program: Option<PathBuf>) {
    let mut m = PROGRAMS.write().unwrap_or_else(|e| e.into_inner());
    match program {
        Some(p) => m.insert(kind.to_string(), p),
        None => m.remove(kind),
    };
}

/// The program provider `kind` is pointed at, if the person chose one.
pub fn program(kind: &str) -> Option<PathBuf> {
    PROGRAMS
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(kind)
        .cloned()
}

/// [`detect_in`], with a chosen program first for each provider that has one and can run; a chosen program that is gone
/// or not runnable falls back to PATH, so a moved binary never hides an installed CLI.
pub fn detect_with(
    reg: &Registry,
    path_var: &str,
    programs: &std::collections::BTreeMap<String, PathBuf>,
) -> Vec<DetectedCli> {
    let mut out = detect_in(reg, path_var);
    for p in &reg.providers {
        let Some(chosen) = programs.get(&p.id).filter(|c| is_exec(c)) else {
            continue;
        };
        out.retain(|d| d.kind != p.id);
        out.push(DetectedCli {
            kind: p.id.clone(),
            name: p.name.clone(),
            path: chosen.clone(),
        });
    }
    // Registry order, as `detect_in` lists them (a stable sort keeps the rest where they were).
    crate::sort::by_key(&mut out, |d| {
        reg.providers
            .iter()
            .position(|q| q.id == d.kind)
            .unwrap_or(usize::MAX)
    });
    out
}

/// The registry's CLIs over `path_var` (the app's own PATH: `seq_clis::detect` hands it the login-shell PATH plus the install
/// folders a Finder-launched app lacks), with the programs the person pointed at.
pub fn detect_on(path_var: &str) -> Vec<DetectedCli> {
    let programs = PROGRAMS.read().unwrap_or_else(|e| e.into_inner()).clone();
    detect_with(crate::providers::registry(), path_var, &programs)
}

/// Where the CLI installers put binaries under a Windows user profile: the native installer
/// (`.local\bin`), npm (`%APPDATA%\npm`), winget links, pnpm, Volta, bun, scoop and opencode.
pub fn windows_user_bin_dirs(
    env: &dyn Fn(&str) -> Option<String>,
    is_dir: &dyn Fn(&Path) -> bool,
) -> Vec<PathBuf> {
    let var = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    // A GUI app can lack APPDATA / LOCALAPPDATA; they live under the profile, which can itself
    // be rebuilt from HOMEDRIVE + HOMEPATH.
    // The machine-wide installers: the GitHub CLI's MSI (`Program Files\GitHub CLI`) and Chocolatey.
    let machine: Vec<PathBuf> = [
        var("ProgramFiles").map(|p| p.join("GitHub CLI")),
        var("ProgramFiles(x86)").map(|p| p.join("GitHub CLI")),
        var("ProgramData").map(|p| p.join("chocolatey").join("bin")),
    ]
    .into_iter()
    .flatten()
    .filter(|d| is_dir(d))
    .collect();
    let Some(profile) = var("USERPROFILE").or_else(|| {
        let (d, p) = (env("HOMEDRIVE")?, env("HOMEPATH")?);
        Some(PathBuf::from(format!("{d}{p}")))
    }) else {
        return machine;
    };
    let roaming = var("APPDATA").unwrap_or_else(|| profile.join("AppData").join("Roaming"));
    let local = var("LOCALAPPDATA").unwrap_or_else(|| profile.join("AppData").join("Local"));
    let user: Vec<PathBuf> = [
        profile.join(".local").join("bin"),
        roaming.join("npm"),
        local.join("Microsoft").join("WinGet").join("Links"),
        local.join("pnpm"),
        local.join("Volta").join("bin"),
        profile.join(".bun").join("bin"),
        profile.join("scoop").join("shims"),
        profile.join(".opencode").join("bin"),
    ]
    .into_iter()
    .filter(|d| is_dir(d))
    .collect();
    user.into_iter().chain(machine).collect()
}

/// `path_var` followed by those of `extra` it does not already hold (compared without case, with
/// either slash and without a trailing one). Entries already on PATH keep their priority.
pub fn with_extra_dirs(path_var: &str, extra: &[PathBuf]) -> String {
    let key = |p: &Path| {
        p.to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    };
    let mut dirs: Vec<PathBuf> = std::env::split_paths(path_var)
        .filter(|d| !d.as_os_str().is_empty())
        .collect();
    let mut seen: Vec<String> = dirs.iter().map(|d| key(d)).collect();
    for d in extra {
        if !seen.contains(&key(d)) {
            seen.push(key(d));
            dirs.push(d.clone());
        }
    }
    std::env::join_paths(&dirs)
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path_var.to_string())
}

/// Windows: PATH plus the profile's usual CLI folders, because a running app does not see PATH
/// changes the installers made after it started. Elsewhere PATH comes back unchanged (the login
/// shell is the source there).
pub fn path_with_user_dirs(path_var: &str) -> String {
    if !cfg!(windows) {
        return path_var.to_string();
    }
    let extra = windows_user_bin_dirs(&|k| std::env::var(k).ok(), &|p| p.is_dir());
    with_extra_dirs(path_var, &extra)
}

/// The launchable extensions of a `PATHEXT` value, in its order, lower case and without the dot (owner decision D3:
/// `.cmd` / `.bat` shims resolve through PATHEXT). Only what CreateProcess can start is kept (`exe`, `com`, `cmd`,
/// `bat`); `.ps1`, `.js` and the other script hosts a person may have added are not programs. Unset or empty: the
/// Windows default `.COM;.EXE;.BAT;.CMD`.
pub fn pathext_exts(pathext: Option<&str>) -> Vec<String> {
    let raw = pathext
        .filter(|v| !v.trim().is_empty())
        .unwrap_or(".COM;.EXE;.BAT;.CMD");
    let mut out: Vec<String> = Vec::new();
    for e in raw.split(';') {
        let e = e.trim().trim_start_matches('.').to_ascii_lowercase();
        if ["exe", "com", "cmd", "bat"].contains(&e.as_str()) && !out.contains(&e) {
            out.push(e);
        }
    }
    if out.is_empty() {
        out = vec!["exe".into(), "cmd".into(), "bat".into()];
    }
    out
}

/// The program a command actually starts. On Windows a bare name spawned with `Command` only finds
/// `name.exe`, but npm installs `name.cmd`: resolve it against the child's PATH (from `env`, else
/// ours) the way cmd.exe does — each directory, each [`pathext_exts`] extension in order. A name
/// with an extension or a directory part comes back as it is.
pub fn resolve_program(program: &Path, env: &[(String, String)]) -> PathBuf {
    let name = program.to_string_lossy();
    if !cfg!(windows) || program.components().count() != 1 || name.contains('.') {
        return program.to_path_buf();
    }
    let pick = |key: &str| {
        env.iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.clone())
    };
    let path = pick("PATH")
        .map(std::ffi::OsString::from)
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default();
    let pathext = pick("PATHEXT").or_else(|| std::env::var("PATHEXT").ok());
    for dir in std::env::split_paths(&path).filter(|d| !d.as_os_str().is_empty()) {
        for ext in pathext_exts(pathext.as_deref()) {
            let cand = dir.join(format!("{name}.{ext}"));
            if cand.is_file() {
                return cand;
            }
        }
    }
    program.to_path_buf()
}

/// The interpreter a script's first line names, and the arguments it gives it: `#!/usr/bin/env node` is `node` with
/// none, `#!/usr/bin/python3 -u` is `python3` with `-u`. `env`'s own flags (`-S`) are skipped. `None` for a first line
/// that is no `#!` line.
pub fn shebang(first_line: &str) -> Option<(String, Vec<String>)> {
    let mut words = first_line.strip_prefix("#!")?.split_whitespace();
    let name = |p: &str| p.rsplit(['/', '\\']).next().unwrap_or(p).to_string();
    let mut program = name(words.next()?);
    if program == "env" {
        program = name(words.find(|w| !w.starts_with('-'))?);
    }
    Some((program, words.map(String::from).collect()))
}

/// How a command starts: the program, and the arguments that go before its own. On Windows a file that starts with
/// `#!` is no program (Unix runs it under the interpreter that line names; Windows refuses it), so there it starts as
/// that interpreter, found on the child's PATH ([`resolve_program`]), with the file as its first argument. `python3`
/// falls back to `python`, the name Windows installs it under. Any other file, and every file on macOS and Linux, is
/// the program itself, resolved the same way.
pub fn launch(program: &Path, env: &[(String, String)]) -> (PathBuf, Vec<String>) {
    let resolved = resolve_program(program, env);
    // A bare name nothing on the PATH answered to is left to the system, not read from the working folder.
    if !cfg!(windows) || resolved.components().count() == 1 {
        return (resolved, vec![]);
    }
    let Some((interpreter, mut lead)) = first_line(&resolved).as_deref().and_then(shebang) else {
        return (resolved, vec![]);
    };
    let found = |name: &str| {
        let p = resolve_program(Path::new(name), env);
        (p.components().count() > 1).then_some(p)
    };
    let interpreter = found(&interpreter)
        .or_else(|| found("python").filter(|_| interpreter == "python3"))
        .unwrap_or_else(|| PathBuf::from(&interpreter));
    lead.push(resolved.to_string_lossy().into_owned());
    (interpreter, lead)
}

/// The first line of `file`, from its first 256 bytes; `None` when it cannot be read.
fn first_line(file: &Path) -> Option<String> {
    use std::io::Read;
    let mut buf = [0u8; 256];
    let n = std::fs::File::open(file).ok()?.read(&mut buf).ok()?;
    String::from_utf8_lossy(&buf[..n])
        .lines()
        .next()
        .map(str::to_string)
}

#[cfg(test)]
mod launch_tests {
    use super::shebang;

    /// The interpreter a `#!` line names, by its file name, with its arguments; `env` passes its own flags over.
    #[test]
    fn a_shebang_line_names_its_interpreter_and_arguments() {
        let read = |line: &str| shebang(line).map(|(p, a)| (p, a.join(" ")));
        let is = |p: &str, a: &str| Some((p.to_string(), a.to_string()));
        assert_eq!(read("#!/usr/bin/env node"), is("node", ""));
        assert_eq!(read("#! /usr/bin/env python3 -u"), is("python3", "-u"));
        assert_eq!(
            read("#!/usr/bin/env -S deno run --allow-net"),
            is("deno", "run --allow-net")
        );
        assert_eq!(read("#!/usr/bin/python3"), is("python3", ""));
        assert_eq!(read("#!/bin/sh -e"), is("sh", "-e"));
        // Negative controls: no `#!` line, and one that names nothing.
        for none in [
            "",
            "MZ\u{90}",
            "// #!/usr/bin/env node",
            "#!",
            "#!/usr/bin/env",
            "#!/usr/bin/env -S",
        ] {
            assert_eq!(read(none), None, "{none:?}");
        }
    }
}
