//! Google's managed Antigravity runtime: target and release-manifest validation.
use crate::{Error, Http, LatestInfo, Result};
use serde::Deserialize;
use std::time::Duration;

pub const ANTIGRAVITY_CLI_MANIFEST_BASE: &str =
    "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests";
pub const ANTIGRAVITY_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(45 * 60);
pub const ANTIGRAVITY_VALIDATION_TIMEOUT: Duration = Duration::from_secs(90);
pub const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;
pub const MAX_EXECUTABLE_BYTES: u64 = 512 * 1024 * 1024;
pub const FREE_SPACE_MARGIN: u64 = 256 * 1024 * 1024;

/// T3's platform name inside managed runtime paths.
pub fn managed_platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

/// T3's architecture name inside managed runtime paths.
pub fn managed_arch() -> Option<&'static str> {
    match std::env::consts::ARCH {
        "x86_64" => Some("x64"),
        "aarch64" => Some("arm64"),
        _ => None,
    }
}

/// The published runtime target for Rust's OS/architecture names.
pub fn target(os: &str, arch: &str, musl: bool) -> Option<String> {
    let os = match os {
        "macos" => "darwin",
        "linux" => "linux",
        "windows" => "windows",
        _ => return None,
    };
    let arch = match arch {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        _ => return None,
    };
    Some(format!(
        "{os}_{arch}{}",
        if os == "linux" && musl { "_musl" } else { "" }
    ))
}

/// Linux musl is detected by its loader path, as T3 does.
pub fn musl_linux() -> bool {
    std::env::consts::OS == "linux"
        && (std::path::Path::new("/lib/libc.musl-x86_64.so.1").exists()
            || std::path::Path::new("/lib/libc.musl-aarch64.so.1").exists())
}

pub fn current_target() -> Option<String> {
    target(std::env::consts::OS, std::env::consts::ARCH, musl_linux())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AntigravityReleaseAsset {
    pub version: String,
    pub url: String,
    pub sha512: String,
    pub executable_name: &'static str,
    pub format: AntigravityAssetFormat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AntigravityAssetFormat {
    TarGzExecutable,
    Executable,
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    url: String,
    sha512: String,
}

fn semver3(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

fn asset_shape(
    os: &str,
    arch: &str,
    musl: bool,
) -> Option<(String, String, &'static str, AntigravityAssetFormat)> {
    let musl = os == "linux" && musl;
    let (folder, file, executable, format) = match (os, arch, musl) {
        ("macos", "x86_64", false) => (
            "darwin-x64",
            "cli_mac_x64.tar.gz",
            "antigravity",
            AntigravityAssetFormat::TarGzExecutable,
        ),
        ("macos", "aarch64", false) => (
            "darwin-arm",
            "cli_mac_arm64.tar.gz",
            "antigravity",
            AntigravityAssetFormat::TarGzExecutable,
        ),
        ("linux", "x86_64", false) => (
            "linux-x64",
            "cli_linux_x64.tar.gz",
            "antigravity",
            AntigravityAssetFormat::TarGzExecutable,
        ),
        ("linux", "aarch64", false) => (
            "linux-arm",
            "cli_linux_arm64.tar.gz",
            "antigravity",
            AntigravityAssetFormat::TarGzExecutable,
        ),
        ("linux", "x86_64", true) => (
            "linux-x64-musl",
            "cli_linux_x64_musl.tar.gz",
            "antigravity",
            AntigravityAssetFormat::TarGzExecutable,
        ),
        ("linux", "aarch64", true) => (
            "linux-arm-musl",
            "cli_linux_arm64_musl.tar.gz",
            "antigravity",
            AntigravityAssetFormat::TarGzExecutable,
        ),
        ("windows", "x86_64", false) => (
            "windows-x64",
            "cli_windows_x64.exe",
            "agy.exe",
            AntigravityAssetFormat::Executable,
        ),
        ("windows", "aarch64", false) => (
            "windows-arm",
            "cli_windows_arm64.exe",
            "agy.exe",
            AntigravityAssetFormat::Executable,
        ),
        _ => return None,
    };
    Some((folder.into(), file.into(), executable, format))
}

/// Parse a manifest and accept only the exact asset URL Google publishes for this target.
pub fn parse_release(
    body: &str,
    os: &str,
    arch: &str,
    musl: bool,
) -> Result<AntigravityReleaseAsset> {
    if target(os, arch, musl).is_none() {
        return Err(Error::Other(format!(
            "no Antigravity runtime for {os}-{arch}"
        )));
    }
    let m: Manifest = crate::json_from_str(body).map_err(|e| Error::Http(e.to_string()))?;
    if !semver3(&m.version) {
        return Err(Error::Http(
            "the Antigravity manifest version is invalid".into(),
        ));
    }
    if m.sha512.len() != 128 || !m.sha512.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(Error::Http(
            "the Antigravity manifest checksum is invalid".into(),
        ));
    }
    let Some((folder, file, executable_name, format)) = asset_shape(os, arch, musl) else {
        return Err(Error::Other(format!(
            "no Antigravity runtime for {os}-{arch}"
        )));
    };
    let prefix = format!(
        "https://storage.googleapis.com/antigravity-public/antigravity-cli/{}-",
        m.version
    );
    let Some(rest) = m.url.strip_prefix(&prefix) else {
        return Err(Error::Http(
            "the Antigravity download URL is not Google's published asset".into(),
        ));
    };
    let Some((digits, path)) = rest.split_once('/') else {
        return Err(Error::Http(
            "the Antigravity download URL is not Google's published asset".into(),
        ));
    };
    if digits.is_empty()
        || !digits.chars().all(|c| c.is_ascii_digit())
        || path != format!("{folder}/{file}")
    {
        return Err(Error::Http(
            "the Antigravity download URL is not the target's published asset".into(),
        ));
    }
    Ok(AntigravityReleaseAsset {
        version: m.version,
        url: m.url,
        sha512: m.sha512.to_ascii_lowercase(),
        executable_name,
        format,
    })
}

/// The newest runtime the manifest service publishes for this computer.
pub fn latest(http: &dyn Http) -> Result<AntigravityReleaseAsset> {
    let target = current_target()
        .ok_or_else(|| Error::Other("this computer has no supported Antigravity runtime".into()))?;
    let body = http.get(&format!("{ANTIGRAVITY_CLI_MANIFEST_BASE}/{target}.json"))?;
    parse_release(
        &body,
        std::env::consts::OS,
        std::env::consts::ARCH,
        musl_linux(),
    )
}

pub(crate) fn latest_info(http: &dyn Http, tool: &str) -> Result<LatestInfo> {
    latest(http).map(|asset| LatestInfo {
        tool: tool.into(),
        version: asset.version,
        source: "antigravity".into(),
        fetched_at: crate::now_ms(),
    })
}

use crate::managed::{
    activate_pointer, ensure_real_directory, executable_has_exec_bit, inspect_record_file,
    is_symlink, lock_managed, prune_stale_staging, read_record, remove_tree_windows_retry,
    rename_windows_retry, set_mode, temp_dir, write_new_file, Inspection, InstallPhase,
    InstallProgress, ManagedExecutable, ManagedSource, RELEASE_RECORD,
};
use crate::BinaryHttp;
use serde::Serialize;
use sha2::{Digest, Sha512};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActiveRelease {
    release_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstalledRelease {
    release_id: String,
    version: String,
    executable: crate::managed::ExecutableRecord,
}

pub fn managed_directory(base_dir: &Path) -> Option<PathBuf> {
    Some(base_dir.join("tools").join("antigravity-acp").join(format!(
        "{}-{}",
        managed_platform(),
        managed_arch()?
    )))
}

fn release_executable(version_dir: &Path, record: &InstalledRelease) -> ManagedExecutable {
    ManagedExecutable {
        executable_path: version_dir.join(&record.executable.name),
        source: ManagedSource::Managed,
        version: Some(record.version.clone()),
        managed_version_directory: Some(version_dir.to_path_buf()),
    }
}

/// Inspect one immutable release directory without following symlinks.
pub fn inspect_antigravity_release(managed_directory: &Path, release_id: &str) -> Inspection {
    let versions = managed_directory.join("versions");
    if is_symlink(managed_directory) || is_symlink(&versions) {
        return Inspection::Incomplete;
    }
    let dir = versions.join(release_id);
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
    let record: InstalledRelease = match read_record(&record_path, "Antigravity install") {
        Ok(r) => r,
        Err(_) => return Inspection::InvalidRecord,
    };
    if record.release_id != release_id
        || record.version.trim().is_empty()
        || record.executable.bytes == 0
        || record.executable.name.is_empty()
        || matches!(record.executable.name.as_str(), "." | "..")
        || record.executable.name.contains(['/', '\\'])
    {
        return Inspection::Incomplete;
    }
    let exe = dir.join(&record.executable.name);
    if is_symlink(&exe) || !exe.is_file() || !executable_has_exec_bit(&exe) {
        return Inspection::Incomplete;
    }
    let bytes = std::fs::metadata(&exe).map(|m| m.len()).unwrap_or(0);
    if bytes != record.executable.bytes {
        return Inspection::Changed;
    }
    Inspection::Valid(release_executable(&dir, &record))
}

/// Resolve the active managed Antigravity runtime, if one is published and intact.
pub fn resolve_managed_antigravity(managed_directory: &Path) -> Result<Option<ManagedExecutable>> {
    if !managed_directory.exists() {
        return Ok(None);
    }
    let _lock = lock_managed(managed_directory, false).map_err(Error::Other)?;
    let active_path = managed_directory.join("active.json");
    if !active_path.exists() {
        return Ok(None);
    }
    let active: ActiveRelease =
        read_record(&active_path, "Antigravity active").map_err(Error::Other)?;
    match inspect_antigravity_release(managed_directory, &active.release_id) {
        Inspection::Valid(x) => Ok(Some(x)),
        other => Err(Error::Other(format!(
            "the managed Antigravity runtime is damaged ({other:?}); install it again"
        ))),
    }
}

fn sha512_file(path: &Path) -> Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha512::new();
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
            "could not inspect the Antigravity archive: {text}"
        )));
    }
    Ok(text.lines().map(str::to_string).collect())
}

fn extract_antigravity(archive: &Path, dest: &Path) -> Result<u64> {
    use std::io::Write;
    let mut command = std::process::Command::new(crate::managed::tar_command());
    command
        .args(["-xOzf", &archive.to_string_lossy(), "antigravity"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    sequence_core::process::hide_console(&mut command);
    let mut child = command.spawn()?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| Error::Other("tar stdout did not open".into()))?;
    let mut stderr_pipe = child.stderr.take();
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut e) = stderr_pipe.take() {
            let _ = e.read_to_string(&mut s);
        }
        s
    });
    let out = write_new_file(dest, &[], Some(0o600)).map_err(Error::Other);
    if out.is_err() {
        let _ = child.kill();
    }
    let mut file = std::fs::OpenOptions::new().append(true).open(dest)?;
    let mut bytes = 0u64;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = stdout.read(&mut buf)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > MAX_EXECUTABLE_BYTES {
            let _ = child.kill();
            let _ = std::fs::remove_file(dest);
            return Err(Error::Other(
                "the Antigravity executable exceeded its allowed size".into(),
            ));
        }
        file.write_all(&buf[..n])?;
    }
    let status = child.wait()?;
    let err = err_thread.join().unwrap_or_default();
    if !status.success() || bytes == 0 {
        let _ = std::fs::remove_file(dest);
        return Err(Error::Other(format!(
            "could not extract the Antigravity executable: {err}"
        )));
    }
    Ok(bytes)
}

fn validate_antigravity_archive(archive: &Path) -> Result<()> {
    let names = tar_lines(archive, false)?;
    let types = tar_lines(archive, true)?;
    if names.len() != types.len() {
        return Err(Error::Other(
            "the Antigravity archive is inconsistent".into(),
        ));
    }
    if names.len() != 1 || names[0] != "antigravity" {
        return Err(Error::Other(
            "the Antigravity archive does not contain exactly one antigravity executable".into(),
        ));
    }
    if !types[0].starts_with('-') {
        return Err(Error::Other(
            "the Antigravity archive entry is not a regular file".into(),
        ));
    }
    Ok(())
}

fn valid_existing(
    managed_directory: &Path,
    release_id: &str,
    asset: &AntigravityReleaseAsset,
    validate: &dyn Fn(&ManagedExecutable, &str) -> std::result::Result<(), String>,
) -> Result<Option<ManagedExecutable>> {
    match inspect_antigravity_release(managed_directory, release_id) {
        Inspection::Valid(x) if x.version.as_deref() == Some(asset.version.as_str()) => {
            validate(&x, &asset.version).map_err(Error::Other)?;
            Ok(Some(x))
        }
        Inspection::Valid(_) => Err(Error::Other(
            "another installation published a different Antigravity release".into(),
        )),
        _ => Ok(None),
    }
}

/// Install or activate Google's verified Antigravity runtime. Publication is all-or-nothing:
/// a checksum, extraction or validation failure leaves the previous active release untouched.
pub fn install_antigravity(
    http: &dyn BinaryHttp,
    base_dir: &Path,
    asset: &AntigravityReleaseAsset,
    cancel: &AtomicBool,
    validate: &dyn Fn(&ManagedExecutable, &str) -> std::result::Result<(), String>,
    progress: &mut dyn FnMut(InstallProgress),
) -> Result<ManagedExecutable> {
    let managed = managed_directory(base_dir)
        .ok_or_else(|| Error::Other("this computer has no supported Antigravity runtime".into()))?;
    ensure_real_directory(&managed).map_err(Error::Other)?;
    let _lock = lock_managed(&managed, true).map_err(Error::Other)?;
    let versions = managed.join("versions");
    ensure_real_directory(&versions).map_err(Error::Other)?;
    prune_stale_staging(&versions, std::time::SystemTime::now());
    let release_id = asset.sha512[..64].to_string();
    let destination = versions.join(&release_id);
    if is_symlink(&destination) {
        return Err(Error::Other(
            "the managed Antigravity destination is a symlink".into(),
        ));
    }
    if let Some(existing) = valid_existing(&managed, &release_id, asset, validate)? {
        let contents = crate::json_to_string(&ActiveRelease {
            release_id: release_id.clone(),
        })
        .map_err(|e| Error::Other(e.to_string()))?;
        activate_pointer(&managed, &managed.join("active.json"), &contents)
            .map_err(Error::Other)?;
        progress(InstallProgress {
            phase: InstallPhase::Succeeded,
            downloaded_bytes: 0,
            total_bytes: None,
            message: None,
        });
        return Ok(existing);
    }

    let staging = temp_dir(&versions, ".install-").map_err(Error::Other)?;
    let mut displaced = false;
    let result = (|| {
        if destination.exists() {
            rename_windows_retry(&destination, &staging.join("displaced")).map_err(Error::Other)?;
            displaced = true;
        }
        let archive = staging.join("download");
        progress(InstallProgress {
            phase: InstallPhase::Downloading,
            downloaded_bytes: 0,
            total_bytes: None,
            message: Some("Downloading the runtime".into()),
        });
        http.download(
            &asset.url,
            &archive,
            MAX_DOWNLOAD_BYTES,
            ANTIGRAVITY_DOWNLOAD_TIMEOUT,
            cancel,
            &mut |bytes| {
                progress(InstallProgress {
                    phase: InstallPhase::Downloading,
                    downloaded_bytes: bytes,
                    total_bytes: None,
                    message: None,
                });
            },
        )?;
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(Error::Other("cancelled".into()));
        }
        if sha512_file(&archive)? != asset.sha512 {
            return Err(Error::Other(
                "The Antigravity download failed its size or checksum check. Nothing was installed.".into(),
            ));
        }
        progress(InstallProgress {
            phase: InstallPhase::Extracting,
            downloaded_bytes: 0,
            total_bytes: None,
            message: Some("Extracting the verified runtime".into()),
        });
        let runtime = staging.join("runtime");
        std::fs::create_dir(&runtime)?;
        let exe = runtime.join(asset.executable_name);
        let bytes = match asset.format {
            AntigravityAssetFormat::Executable => {
                let size = std::fs::metadata(&archive)?.len();
                if size == 0 || size > MAX_EXECUTABLE_BYTES {
                    return Err(Error::Other(
                        "the Antigravity executable exceeded its allowed size".into(),
                    ));
                }
                std::fs::copy(&archive, &exe)?;
                size
            }
            AntigravityAssetFormat::TarGzExecutable => {
                validate_antigravity_archive(&archive)?;
                extract_antigravity(&archive, &exe)?
            }
        };
        let _ = std::fs::remove_file(&archive);
        set_mode(&exe, 0o755).map_err(Error::Other)?;
        let candidate = ManagedExecutable {
            executable_path: exe.clone(),
            source: ManagedSource::Managed,
            version: Some(asset.version.clone()),
            managed_version_directory: Some(runtime.clone()),
        };
        progress(InstallProgress {
            phase: InstallPhase::Verifying,
            downloaded_bytes: 0,
            total_bytes: None,
            message: Some("Checking the downloaded runtime".into()),
        });
        validate(&candidate, &asset.version).map_err(Error::Other)?;
        let record = InstalledRelease {
            release_id: release_id.clone(),
            version: asset.version.clone(),
            executable: crate::managed::ExecutableRecord {
                name: asset.executable_name.into(),
                bytes,
            },
        };
        write_new_file(
            &runtime.join(RELEASE_RECORD),
            crate::json_to_string(&record)
                .map_err(|e| Error::Other(e.to_string()))?
                .as_bytes(),
            Some(0o600),
        )
        .map_err(Error::Other)?;
        set_mode(&exe, 0o555).map_err(Error::Other)?;
        set_mode(&runtime.join(RELEASE_RECORD), 0o400).map_err(Error::Other)?;
        rename_windows_retry(&runtime, &destination).map_err(Error::Other)?;
        let contents = crate::json_to_string(&ActiveRelease {
            release_id: release_id.clone(),
        })
        .map_err(|e| Error::Other(e.to_string()))?;
        activate_pointer(&managed, &managed.join("active.json"), &contents)
            .map_err(Error::Other)?;
        Ok(candidate)
    })();

    match result {
        Ok(mut candidate) => {
            candidate.managed_version_directory = Some(destination.clone());
            candidate.executable_path = destination.join(asset.executable_name);
            if let Ok(entries) = std::fs::read_dir(&versions) {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let Some(name) = name.to_str() else { continue };
                    if name != release_id
                        && name.len() == 64
                        && name
                            .chars()
                            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
                    {
                        let _ = remove_tree_windows_retry(&entry.path());
                    }
                }
            }
            let _ = remove_tree_windows_retry(&staging);
            progress(InstallProgress {
                phase: InstallPhase::Succeeded,
                downloaded_bytes: 0,
                total_bytes: None,
                message: None,
            });
            Ok(candidate)
        }
        Err(e) => {
            if destination.exists() && !displaced {
                let _ = remove_tree_windows_retry(&destination);
            }
            if displaced && staging.join("displaced").exists() {
                let _ = remove_tree_windows_retry(&destination);
                let _ = rename_windows_retry(&staging.join("displaced"), &destination);
            }
            let _ = remove_tree_windows_retry(&staging);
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

/// A conservative fallback validator: the runtime must answer `--version` with the expected version.
pub fn validate_version(
    executable: &ManagedExecutable,
    expected: &str,
) -> std::result::Result<(), String> {
    let got = crate::read_version_within(
        &executable.executable_path,
        &[],
        ANTIGRAVITY_VALIDATION_TIMEOUT,
    )
    .ok_or_else(|| "the downloaded runtime did not answer --version".to_string())?;
    if got == expected {
        Ok(())
    } else {
        Err(
            "the downloaded runtime did not identify as the expected Google Antigravity release"
                .into(),
        )
    }
}
