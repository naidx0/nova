//! The ACP registry (cdn.agentclientprotocol.com): the public list of ACP agents and how each one is started. Nov 20,
//! OpenBot's shape: an entry is read only when every field passes (an id of lowercase letters, digits, `.`, `_` and
//! `-`; https addresses with no user; an exact package version), a bad entry is skipped and a repeated id keeps its
//! first. An `npx` or `uvx` entry starts through that runner found on PATH; otherwise the program it ships for this
//! computer is downloaded, checked against its sha256 when the registry gives one, and unpacked ([`unpack`]).
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

/// The registry's address.
pub const REGISTRY_URL: &str =
    "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";
/// The most bytes the registry is read to.
pub const REGISTRY_MAX: usize = 8 * 1024 * 1024;
const MAX_AGENTS: usize = 1000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Package {
    pub package: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Binary {
    pub archive: String,
    pub cmd: String,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// How a registry agent starts on this computer ([`RegistryAgent::launch`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Launch {
    /// A runner on PATH and its argv.
    Run(PathBuf, Vec<String>),
    /// A program to download and unpack first.
    Download(Binary),
}

/// This computer's key in a registry entry's `binary` map: `darwin`, `linux` or `windows`, then `aarch64` or
/// `x86_64`.
pub fn platform() -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    format!("{os}-{}", std::env::consts::ARCH)
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Distribution {
    #[serde(default)]
    pub npx: Option<Package>,
    #[serde(default)]
    pub uvx: Option<Package>,
    /// Keyed by platform ("darwin-aarch64", "linux-x86_64", ...).
    #[serde(default)]
    pub binary: BTreeMap<String, Binary>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistryAgent {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    #[serde(default)]
    pub website: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    pub distribution: Distribution,
}

fn plain(s: &str, max: usize) -> bool {
    s.chars().count() <= max && !s.chars().any(|c| c == '\0' || c == '\r' || c == '\n')
}

fn https(s: &str) -> bool {
    s.len() <= 2048
        && s.strip_prefix("https://")
            .and_then(|rest| rest.split(['/', '?', '#']).next())
            .is_some_and(|host| !host.is_empty() && !host.contains('@'))
}

fn id_ok(s: &str) -> bool {
    let mut cs = s.chars();
    s.len() <= 128
        && cs
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && cs.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || ".-_".contains(c))
}

/// `1.2.3`, with an optional `v`, pre-release and build: an exact version, never a range or `latest`.
fn exact_version(v: &str) -> bool {
    let v = v.strip_prefix('v').unwrap_or(v);
    let core = v.split(['-', '+']).next().unwrap_or("");
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// `name@1.2.3` or `@scope/name@1.2.3` (npm); `name==1.2.3` or `name@1.2.3` (uv).
fn pinned(package: &str, uv: bool) -> bool {
    let split = match (uv, package.rsplit_once("==")) {
        (true, Some(p)) => Some(p),
        _ => package
            .rsplit_once('@')
            .filter(|(name, _)| !name.is_empty()),
    };
    split.is_some_and(|(name, version)| {
        let name = name.strip_prefix('@').unwrap_or(name);
        !name.is_empty()
            && name.len() <= 256
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c))
            && exact_version(version)
    })
}

fn args_ok(args: &[String]) -> bool {
    args.len() <= 32 && args.iter().all(|a| plain(a, 1024))
}

fn package_ok(p: &Package, uv: bool) -> bool {
    pinned(&p.package, uv)
        && args_ok(&p.args)
        && p.env.iter().all(|(k, v)| {
            k.chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && plain(v, 1024)
        })
}

impl RegistryAgent {
    /// Every rule the module names; false skips the entry.
    pub fn is_valid(&self) -> bool {
        let d = &self.distribution;
        id_ok(&self.id)
            && plain(&self.name, 160)
            && !self.name.trim().is_empty()
            && plain(&self.version, 128)
            && self.description.chars().count() <= 4096
            && self.website.as_deref().is_none_or(https)
            && d.npx.as_ref().is_none_or(|p| package_ok(p, false))
            && d.uvx.as_ref().is_none_or(|p| package_ok(p, true))
            && d.binary.values().all(|b| {
                https(&b.archive)
                    && plain(&b.cmd, 1024)
                    && cmd_ok(&b.cmd)
                    && args_ok(&b.args)
                    && b.sha256
                        .as_deref()
                        .is_none_or(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
            })
            && (d.npx.is_some() || d.uvx.is_some() || !d.binary.is_empty())
    }

    /// How this entry starts here: through its `npx`, else its `uvx` runner when that runner is on `dirs`, else
    /// the program it ships for `platform` ([`platform`]), to download. Err says what is missing in plain words.
    pub fn launch(&self, dirs: &[PathBuf], platform: &str) -> Result<Launch, String> {
        let d = &self.distribution;
        let mut missing = None;
        for (bin, p) in [("npx", &d.npx), ("uvx", &d.uvx)] {
            let Some(p) = p else { continue };
            if !p.env.is_empty() {
                return Err(self.needs_settings());
            }
            let found = sequence_core::detect::candidates(bin, dirs, cfg!(windows))
                .into_iter()
                .find(|p| p.is_file());
            let Some(path) = found else {
                missing.get_or_insert(bin);
                continue;
            };
            let mut args = match bin {
                "npx" => vec!["-y".to_string(), p.package.clone()],
                _ => vec![p.package.clone()],
            };
            args.extend(p.args.iter().cloned());
            return Ok(Launch::Run(path, args));
        }
        if let Some(b) = self.binary_for(platform) {
            if !b.env.is_empty() {
                return Err(self.needs_settings());
            }
            return Ok(Launch::Download(b.clone()));
        }
        Err(match missing {
            Some(bin) => format!(
                "{} starts with {bin}, which is not on this computer.",
                self.name
            ),
            None => format!(
                "{} has no download for this computer ({platform}).",
                self.name
            ),
        })
    }

    fn needs_settings(&self) -> String {
        format!(
            "{} needs settings of its own, which Sequence cannot keep for an added agent yet.",
            self.name
        )
    }

    /// The program it ships for `platform`; on Linux a musl build when no glibc one is listed.
    pub fn binary_for(&self, platform: &str) -> Option<&Binary> {
        let b = &self.distribution.binary;
        b.get(platform).or_else(|| {
            platform
                .starts_with("linux-")
                .then(|| b.get(&format!("{platform}-musl")))
                .flatten()
        })
    }
}

/// `cmd` names a file inside the unpacked folder: relative, no `..`, no root.
fn cmd_ok(cmd: &str) -> bool {
    let p = Path::new(cmd);
    !cmd.is_empty()
        && p.is_relative()
        && !p.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        })
}

/// Whether `bytes` match `b`'s sha256; `None` when the registry gives no checksum.
pub fn checksum_matches(bytes: &[u8], b: &Binary) -> Option<bool> {
    use sha2::{Digest, Sha256};
    let want = b.sha256.as_deref()?;
    let got: String = Sha256::digest(bytes)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect();
    Some(got.eq_ignore_ascii_case(want))
}

/// Unpack a downloaded `b` into the empty folder `dir` (tar.gz, tar.bz2, tar.xz, zip, or a bare program) with the
/// system's own `tar` (`unzip` for a zip on Linux, whose GNU tar reads none), and return its program, made runnable.
/// Bytes that do not match the registry's sha256 are refused before anything is written. Err in plain words.
pub fn unpack(bytes: &[u8], b: &Binary, dir: &Path) -> Result<PathBuf, String> {
    if checksum_matches(bytes, b) == Some(false) {
        return Err("The download does not match the checksum the registry lists.".into());
    }
    if !cmd_ok(&b.cmd) {
        return Err(format!(
            "The registry names its program as {}, outside its folder.",
            b.cmd
        ));
    }
    let name = b
        .archive
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let tar = [".tar.gz", ".tgz", ".tar.bz2", ".tbz2", ".tar.xz", ".tar"]
        .iter()
        .any(|e| name.ends_with(e));
    let zip = name.ends_with(".zip");
    let program = dir.join(b.cmd.trim_start_matches("./"));
    if tar || zip {
        let file = dir.join(if zip {
            ".download.zip"
        } else {
            ".download.tar"
        });
        std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
        let mut c = if zip && cfg!(target_os = "linux") {
            let mut c = std::process::Command::new("unzip");
            c.arg("-q").arg(&file).arg("-d").arg(dir);
            c
        } else {
            let mut c = std::process::Command::new("tar");
            c.arg("-xf").arg(&file).arg("-C").arg(dir);
            c
        };
        sequence_core::process::hide_console(&mut c);
        let out = c
            .output()
            .map_err(|e| format!("Could not unpack the download: {e}"))?;
        let _ = std::fs::remove_file(&file);
        if !out.status.success() {
            let said = String::from_utf8_lossy(&out.stderr);
            return Err(format!("Could not unpack the download: {}", said.trim()));
        }
    } else {
        if let Some(parent) = program.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&program, bytes).map_err(|e| e.to_string())?;
    }
    let inside = program
        .canonicalize()
        .ok()
        .zip(dir.canonicalize().ok())
        .is_some_and(|(p, d)| p.starts_with(d) && p.is_file());
    if !inside {
        return Err(format!("The download has no {} in it.", b.cmd));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    Ok(program)
}

/// The registry's agents that pass every rule, in its order, each id once. Err when the bytes are not the registry.
pub fn parse(bytes: &[u8]) -> Result<Vec<RegistryAgent>, String> {
    let bad = || "The ACP registry sent something that is not its list of agents.".to_string();
    let v: Value = crate::json_from_slice(bytes).map_err(|_| bad())?;
    let agents = v.get("agents").and_then(Value::as_array).ok_or_else(bad)?;
    if agents.len() > MAX_AGENTS {
        return Err(bad());
    }
    let mut ids = HashSet::new();
    Ok(agents
        .iter()
        .filter_map(|a| serde_json::from_value::<RegistryAgent>(a.clone()).ok())
        .filter(|a| a.is_valid() && ids.insert(a.id.clone()))
        .collect())
}
