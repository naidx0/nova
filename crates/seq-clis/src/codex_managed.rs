//! Managed Codex fallback: upstream GitHub release resolution, archive validation, and
//! all-or-nothing publication. It is used only when no package manager can install Codex.
use crate::managed::{
    activate_pointer, ensure_real_directory, executable_has_exec_bit, inspect_record_file,
    is_symlink, lock_managed, prune_stale_staging, read_record, remove_tree_windows_retry,
    rename_windows_retry, set_mode, temp_dir, write_new_file, Inspection, InstallPhase,
    InstallProgress, ManagedExecutable, ManagedSource, RELEASE_RECORD,
};
use crate::{BinaryHttp, Error, Http, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

pub const CODEX_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(45 * 60);
pub const CODEX_VALIDATION_TIMEOUT: Duration = Duration::from_secs(90);
pub const UNKNOWN_ARCHIVE_MAX_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_ARCHIVE_ENTRIES: usize = 10_000;

#[derive(Debug, Clone, PartialEq)]
pub struct CodexRelease {
    pub version: String,
    pub target: String,
    pub url: String,
    pub sha256: String,
    pub bytes: Option<u64>,
}

pub fn target(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("macos", "aarch64") => Some("aarch64-apple-darwin"),
        ("macos", "x86_64") => Some("x86_64-apple-darwin"),
        ("linux", "aarch64") => Some("aarch64-unknown-linux-musl"),
        ("linux", "x86_64") => Some("x86_64-unknown-linux-musl"),
        ("windows", "aarch64") => Some("aarch64-pc-windows-msvc"),
        ("windows", "x86_64") => Some("x86_64-pc-windows-msvc"),
        _ => None,
    }
}

pub fn current_target() -> Option<&'static str> {
    target(std::env::consts::OS, std::env::consts::ARCH)
}

pub fn asset_name(target: &str) -> String {
    format!("codex-package-{target}.tar.gz")
}

pub fn release_url(version: &str, target: &str) -> String {
    format!(
        "https://github.com/openai/codex/releases/download/rust-v{version}/{}",
        asset_name(target)
    )
}

/// T3's SHA256SUMS parser: hexadecimal sum, optional binary marker, filename.
pub fn parse_sha256sums(text: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let Some(sum) = it.next() else { continue };
        let Some(file) = it.next() else { continue };
        let file = file.strip_prefix('*').unwrap_or(file);
        if sum.len() == 64 && sum.chars().all(|c| c.is_ascii_hexdigit()) && !file.is_empty() {
            out.insert(file.into(), sum.to_ascii_lowercase());
        }
    }
    out
}

fn pinned(target: &str) -> Option<(&'static str, &'static str)> {
    const V: &str = "0.166.0";
    let sum = match target {
        "aarch64-apple-darwin" => {
            "55a440cb579f970abe7c79ab181e54b0ea4c419be99f333bbd868eebac9c21f0"
        }
        "x86_64-apple-darwin" => "1cb65690230be5982c654ba2655e3a3b594dce9c55b780e78bfdfeff829d7ad9",
        "aarch64-unknown-linux-musl" => {
            "7821b77dda2e6283fb1f63f3165177a271da8833e857cf673c6ca1c9db3bfcc6"
        }
        "x86_64-unknown-linux-musl" => {
            "1d44b28bc4ac9937d7d3532264baa68a507ce364956a0d4ebb856f331cdee254"
        }
        "aarch64-pc-windows-msvc" => {
            "9383152a72f97bb5dd148493c8214e4fed38d805aa2c3297cb3739f7f130becf"
        }
        "x86_64-pc-windows-msvc" => {
            "d559bb88e74d471265857b93b7f19bc250dae527673b9191b33534478093f6bc"
        }
        _ => return None,
    };
    Some((V, sum))
}

fn release(version: &str, target: &str, sha256: &str) -> CodexRelease {
    CodexRelease {
        version: version.into(),
        target: target.into(),
        url: release_url(version, target),
        sha256: sha256.to_ascii_lowercase(),
        bytes: None,
    }
}

/// Resolve the newest upstream release when npm and GitHub agree, otherwise the pinned fallback.
pub fn resolve_release_for(http: &dyn Http, target: &str) -> Result<Option<CodexRelease>> {
    let upstream = (|| -> Option<CodexRelease> {
        let body = http
            .get("https://registry.npmjs.org/@openai/codex/latest")
            .ok()?;
        let json: serde_json::Value = crate::json_from_str(&body).ok()?;
        let version = json.get("version")?.as_str()?;
        let sums_url = format!(
            "https://github.com/openai/codex/releases/download/rust-v{version}/codex-package_SHA256SUMS"
        );
        let sums = http.get(&sums_url).ok()?;
        let sha = parse_sha256sums(&sums).get(&asset_name(target))?.clone();
        Some(release(version, target, &sha))
    })();
    if let Some(upstream) = upstream {
        if let Some((pinned_version, _)) = pinned(target) {
            if crate::cmp_versions(&upstream.version, pinned_version) == std::cmp::Ordering::Greater
            {
                return Ok(Some(upstream));
            }
        } else {
            return Ok(Some(upstream));
        }
    }
    Ok(pinned(target).map(|(version, sha)| release(version, target, sha)))
}

pub fn resolve_release(http: &dyn Http) -> Result<Option<CodexRelease>> {
    let Some(t) = current_target() else {
        return Ok(None);
    };
    resolve_release_for(http, t)
}

pub fn managed_directory(base_dir: &Path) -> PathBuf {
    base_dir.join("tools").join("codex")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActiveRelease {
    version: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstalledRelease {
    version: String,
    target: String,
    sha256: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackageManifest {
    layout_version: u32,
    version: String,
    target: String,
    entrypoint: String,
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.into()
    }
}

fn executable_path(version_dir: &Path) -> PathBuf {
    version_dir.join("bin").join(exe("codex"))
}

fn managed_exec(version_dir: &Path, version: &str) -> ManagedExecutable {
    ManagedExecutable {
        executable_path: executable_path(version_dir),
        source: ManagedSource::Managed,
        version: Some(version.into()),
        managed_version_directory: Some(version_dir.into()),
    }
}

pub fn inspect_codex_release(managed_directory: &Path, version: &str) -> Inspection {
    let versions = managed_directory.join("versions");
    if is_symlink(managed_directory) || is_symlink(&versions) {
        return Inspection::Incomplete;
    }
    let dir = versions.join(version);
    if is_symlink(&dir) || !dir.is_dir() {
        return Inspection::Incomplete;
    }
    let record_path = dir.join(RELEASE_RECORD);
    if is_symlink(&record_path) || !record_path.exists() {
        return Inspection::Incomplete;
    }
    if inspect_record_file(&record_path) == Some(false) {
        return Inspection::InvalidRecord;
    }
    let record: InstalledRelease = match read_record(&record_path, "Codex install") {
        Ok(r) => r,
        Err(_) => return Inspection::InvalidRecord,
    };
    if record.version != version || record.target.trim().is_empty() {
        return Inspection::Incomplete;
    }
    if validate_layout(&dir, &record.version, &record.target).is_err() {
        return Inspection::Incomplete;
    }
    Inspection::Valid(managed_exec(&dir, version))
}

pub fn resolve_managed_codex(managed_directory: &Path) -> Result<Option<ManagedExecutable>> {
    if !managed_directory.exists() {
        return Ok(None);
    }
    let _lock = lock_managed(managed_directory, false).map_err(Error::Other)?;
    let active_path = managed_directory.join("active.json");
    if !active_path.exists() {
        return Ok(None);
    }
    let active: ActiveRelease = read_record(&active_path, "Codex active").map_err(Error::Other)?;
    match inspect_codex_release(managed_directory, &active.version) {
        Inspection::Valid(x) => Ok(Some(x)),
        other => Err(Error::Other(format!(
            "the managed Codex runtime is damaged ({other:?}); install it again"
        ))),
    }
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn tar_lines(archive: &Path, verbose: bool) -> Result<Vec<String>> {
    let flag = if verbose { "-tvzf" } else { "-tzf" };
    let (ok, text) = crate::run_capture(
        &[
            crate::managed::tar_command(),
            flag.into(),
            archive.to_string_lossy().into_owned(),
        ],
        &[],
        Duration::from_secs(60),
    )?;
    if !ok {
        return Err(Error::Other(format!(
            "could not inspect the Codex archive: {text}"
        )));
    }
    Ok(text.lines().map(str::to_string).collect())
}

pub fn valid_archive_member_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains('\\')
        && name
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != ".." && !part.contains(':'))
}

fn validate_archive(archive: &Path) -> Result<()> {
    let names = tar_lines(archive, false)?;
    let types = tar_lines(archive, true)?;
    if names.len() > MAX_ARCHIVE_ENTRIES || names.len() != types.len() {
        return Err(Error::Other(
            "the Codex archive is not a supported package".into(),
        ));
    }
    for (name, type_line) in names.iter().zip(types.iter()) {
        let t = type_line.chars().next().unwrap_or('?');
        if t != '-' && t != 'd' {
            return Err(Error::Other(
                "the Codex archive contains a link or special file".into(),
            ));
        }
        let checked = if t == 'd' {
            name.strip_suffix('/').unwrap_or(name)
        } else {
            name
        };
        if !valid_archive_member_name(checked) {
            return Err(Error::Other(
                "the Codex archive contains an unsafe path".into(),
            ));
        }
    }
    Ok(())
}

fn extract_archive(archive: &Path, runtime: &Path) -> Result<()> {
    let archive = archive.to_string_lossy().into_owned();
    let runtime_s = runtime.to_string_lossy().into_owned();
    let (ok, text) = crate::run_capture(
        &[
            crate::managed::tar_command(),
            "-xzf".into(),
            archive,
            "-C".into(),
            runtime_s,
        ],
        &[],
        Duration::from_secs(120),
    )?;
    if ok {
        Ok(())
    } else {
        Err(Error::Other(format!(
            "could not extract the Codex archive: {text}"
        )))
    }
}

fn validate_layout(dir: &Path, version: &str, target: &str) -> std::result::Result<(), String> {
    let manifest_path = dir.join("codex-package.json");
    let manifest: PackageManifest = read_record(&manifest_path, "Codex package")?;
    let expected_entrypoint = if cfg!(windows) {
        "bin/codex.exe"
    } else {
        "bin/codex"
    };
    if manifest.layout_version != 1
        || manifest.version != version
        || manifest.target != target
        || manifest.entrypoint != expected_entrypoint
    {
        return Err("the Codex package layout is not the expected release".into());
    }
    for rel in [
        expected_entrypoint,
        if cfg!(windows) {
            "bin/codex-code-mode-host.exe"
        } else {
            "bin/codex-code-mode-host"
        },
        if cfg!(windows) {
            "codex-path/rg.exe"
        } else {
            "codex-path/rg"
        },
    ] {
        let p = dir.join(rel);
        if is_symlink(&p)
            || !p.is_file()
            || std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0) == 0
            || !executable_has_exec_bit(&p)
        {
            return Err(format!("the Codex package is missing {rel}"));
        }
    }
    Ok(())
}

fn validate_existing(
    managed_directory: &Path,
    release: &CodexRelease,
    validate: &dyn Fn(&ManagedExecutable, &str) -> std::result::Result<(), String>,
) -> Result<Option<ManagedExecutable>> {
    match inspect_codex_release(managed_directory, &release.version) {
        Inspection::Valid(x) if x.version.as_deref() == Some(release.version.as_str()) => {
            validate(&x, &release.version).map_err(Error::Other)?;
            Ok(Some(x))
        }
        _ => Ok(None),
    }
}

pub fn install_codex(
    http: &dyn BinaryHttp,
    base_dir: &Path,
    release: &CodexRelease,
    cancel: &AtomicBool,
    validate: &dyn Fn(&ManagedExecutable, &str) -> std::result::Result<(), String>,
    progress: &mut dyn FnMut(InstallProgress),
) -> Result<ManagedExecutable> {
    let managed = managed_directory(base_dir);
    ensure_real_directory(&managed).map_err(Error::Other)?;
    let _lock = lock_managed(&managed, true).map_err(Error::Other)?;
    let versions = managed.join("versions");
    ensure_real_directory(&versions).map_err(Error::Other)?;
    prune_stale_staging(&versions, std::time::SystemTime::now());
    let destination = versions.join(&release.version);
    if is_symlink(&destination) {
        return Err(Error::Other(
            "the managed Codex destination is a symlink".into(),
        ));
    }
    if let Some(existing) = validate_existing(&managed, release, validate)? {
        let active = crate::json_to_string(&ActiveRelease {
            version: release.version.clone(),
        })
        .map_err(|e| Error::Other(e.to_string()))?;
        activate_pointer(&managed, &managed.join("active.json"), &active).map_err(Error::Other)?;
        progress(InstallProgress::new(InstallPhase::Succeeded));
        return Ok(existing);
    }

    let staging = temp_dir(&versions, ".install-").map_err(Error::Other)?;
    let result = (|| {
        let archive = staging.join("download.tar.gz");
        progress(InstallProgress {
            phase: InstallPhase::Downloading,
            downloaded_bytes: 0,
            total_bytes: release.bytes,
            message: Some("Downloading Codex".into()),
        });
        http.download(
            &release.url,
            &archive,
            release.bytes.unwrap_or(UNKNOWN_ARCHIVE_MAX_BYTES),
            CODEX_DOWNLOAD_TIMEOUT,
            cancel,
            &mut |bytes| {
                progress(InstallProgress {
                    phase: InstallPhase::Downloading,
                    downloaded_bytes: bytes,
                    total_bytes: release.bytes,
                    message: None,
                });
            },
        )?;
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(Error::Other("cancelled".into()));
        }
        let size = std::fs::metadata(&archive)?.len();
        if release.bytes.is_some_and(|expected| expected != size)
            || sha256_file(&archive)? != release.sha256
        {
            return Err(Error::Other(
                "The Codex download failed its size or checksum check. Nothing was installed."
                    .into(),
            ));
        }
        validate_archive(&archive)?;
        progress(InstallProgress::new(InstallPhase::Extracting));
        let runtime = staging.join("runtime");
        std::fs::create_dir(&runtime)?;
        extract_archive(&archive, &runtime)?;
        let _ = std::fs::remove_file(&archive);
        validate_layout(&runtime, &release.version, &release.target).map_err(Error::Other)?;
        let candidate = managed_exec(&runtime, &release.version);
        progress(InstallProgress::new(InstallPhase::Verifying));
        validate(&candidate, &release.version).map_err(Error::Other)?;
        let record = InstalledRelease {
            version: release.version.clone(),
            target: release.target.clone(),
            sha256: release.sha256.clone(),
        };
        write_new_file(
            &runtime.join(RELEASE_RECORD),
            crate::json_to_string(&record)
                .map_err(|e| Error::Other(e.to_string()))?
                .as_bytes(),
            Some(0o600),
        )
        .map_err(Error::Other)?;
        for rel in [
            "bin/codex",
            "bin/codex.exe",
            "bin/codex-code-mode-host",
            "bin/codex-code-mode-host.exe",
            "codex-path/rg",
            "codex-path/rg.exe",
        ] {
            let p = runtime.join(rel);
            if p.exists() {
                set_mode(&p, 0o555).map_err(Error::Other)?;
            }
        }
        set_mode(&runtime.join(RELEASE_RECORD), 0o400).map_err(Error::Other)?;
        if destination.exists() {
            remove_tree_windows_retry(&destination).map_err(Error::Other)?;
        }
        rename_windows_retry(&runtime, &destination).map_err(Error::Other)?;
        let active = crate::json_to_string(&ActiveRelease {
            version: release.version.clone(),
        })
        .map_err(|e| Error::Other(e.to_string()))?;
        activate_pointer(&managed, &managed.join("active.json"), &active).map_err(Error::Other)?;
        Ok(candidate)
    })();
    let _ = remove_tree_windows_retry(&staging);
    match result {
        Ok(mut candidate) => {
            candidate.managed_version_directory = Some(destination.clone());
            candidate.executable_path = executable_path(&destination);
            progress(InstallProgress::new(InstallPhase::Succeeded));
            Ok(candidate)
        }
        Err(e) => {
            progress(InstallProgress {
                phase: InstallPhase::Failed,
                downloaded_bytes: 0,
                total_bytes: None,
                message: Some(e.to_string()),
            });
            Err(e)
        }
    }
}

/// Remove Sequence's managed Codex tree. Callers must first protect any explicit binary path inside it.
pub fn remove_managed_codex(base_dir: &Path) -> Result<()> {
    remove_tree_windows_retry(&managed_directory(base_dir)).map_err(Error::Other)
}
