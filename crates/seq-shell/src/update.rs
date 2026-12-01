//! The app updating itself from the Nova releases on GitHub (naidx0/nova).
//!
//! The feed is that repo's releases list ([`DEFAULT_FEED`], unauthenticated; `SEQUENCE_UPDATE_FEED` points it at a
//! mirror or a test's `file://` copy). A release counts as Nova only when it carries a [`MANIFEST`] asset
//! (`{version, notes, platforms: {<target triple>: {url, sha256, size}}}`); every other release is ignored, whatever its
//! tag. A feed URL that answers with one manifest object instead of a list is read as that one release.
//!
//! `download` saves this platform's archive (`Nova-<triple>.zip`) under `<data dir>/updates/<version>/`, refuses one
//! whose size or sha256 differs from the manifest, and unpacks it beside it. `stage` writes `<data dir>/updates/
//! pending.txt` (one line: the unpacked folder). On the next start, before anything else, `apply_pending` puts it in
//! place of the running install: the whole `Nova.app` on a Mac (wherever it lives), `sequence.exe` and `seqd.exe` on
//! Windows. What it replaced is kept as `<name>.old` until the new app starts, which removes it.
//!
//! A `file://` URL is read from disk; anything else goes through the system `curl` (as `seq_clis::CurlHttp` does: no TLS
//! in our binary).
use crate::R;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The Nova releases list: public, read without a token.
pub const DEFAULT_FEED: &str = "https://api.github.com/repos/naidx0/nova/releases";
/// The asset that makes a release a Nova release.
pub const MANIFEST: &str = "nova.json";
/// T3 Code's cadence (apps/desktop/src/updates/DesktopUpdates.ts): the first automatic check this long after start...
pub const STARTUP_DELAY: Duration = Duration::from_secs(15);
/// ...then one every four hours. A failed check is quiet and waits for the next one.
pub const POLL_EVERY: Duration = Duration::from_secs(4 * 60 * 60);
/// Set on the process "Restart now" starts: it waits for the app it replaces to let go of the store.
pub const RELAUNCH_ENV: &str = "SEQUENCE_RELAUNCH";

/// The feed URL: `$SEQUENCE_UPDATE_FEED`, else [`DEFAULT_FEED`].
pub fn feed_url() -> String {
    std::env::var("SEQUENCE_UPDATE_FEED")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_FEED.into())
}

/// This build's target triple, the key of its download in a manifest.
pub fn platform() -> &'static str {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "aarch64-apple-darwin"
    } else if cfg!(target_os = "macos") {
        "x86_64-apple-darwin"
    } else if cfg!(all(windows, target_arch = "aarch64")) {
        "aarch64-pc-windows-msvc"
    } else if cfg!(windows) {
        "x86_64-pc-windows-msvc"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64-unknown-linux-gnu"
    } else {
        "x86_64-unknown-linux-gnu"
    }
}

/// The archive a release carries for `platform`.
pub fn archive_name(platform: &str) -> String {
    format!("Nova-{platform}.zip")
}

/// One Nova release, with this platform's download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

/// `nova.json`, as `scripts/release.mjs` writes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    pub platforms: BTreeMap<String, Asset>,
}

/// One platform's download in a manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Deserialize)]
struct GhRelease {
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}
#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// What a check found: every Nova release for this platform, newest first, and the newest above the running app.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Checked {
    pub releases: Vec<Release>,
    pub newer: Option<Release>,
}

/// What the Updates card shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UpdateState {
    /// "Nova 0.x.y, up to date".
    UpToDate { current: String },
    /// "0.x.z is available", Notes folded, an Update pill.
    Available { current: String, release: Release },
    /// The Update pill's progress bar.
    Downloading {
        release: Release,
        done: u64,
        total: u64,
    },
    /// "Restart now": downloaded, verified and staged for the next start.
    Ready { release: Release, path: String },
}

impl UpdateState {
    /// The card's state after a check.
    pub fn from_check(current: &str, found: Option<Release>) -> Self {
        match found {
            Some(release) => UpdateState::Available {
                current: current.into(),
                release,
            },
            None => UpdateState::UpToDate {
                current: current.into(),
            },
        }
    }
}

/// Semver order (`0.10.0` above `0.9.1`, `1.0.0-rc.1` below `1.0.0`), never string order.
pub fn cmp_versions(a: &str, b: &str) -> std::cmp::Ordering {
    seq_clis::cmp_versions(a, b)
}

/// The automatic check's alert shows once per version: only for a version above the last one it showed.
pub fn should_alert(found: &str, last_alerted: Option<&str>) -> bool {
    last_alerted.is_none_or(|seen| cmp_versions(found, seen) == std::cmp::Ordering::Greater)
}

fn file_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    // file:///C:/x -> C:/x on Windows; file:///tmp/x -> /tmp/x elsewhere.
    let rest = if cfg!(windows) {
        rest.trim_start_matches('/')
    } else {
        rest
    };
    Some(PathBuf::from(rest))
}

fn curl(args: &[&str]) -> R<std::process::Child> {
    let mut c = std::process::Command::new("curl");
    c.args(["-fsSL", "--max-time", "600"]).args(args);
    c.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    sequence_core::process::hide_console(&mut c);
    c.spawn().map_err(|e| format!("Could not start curl: {e}"))
}

fn get_text(url: &str) -> R<String> {
    if let Some(p) = file_path(url) {
        return std::fs::read_to_string(&p)
            .map_err(|e| format!("Could not read the update feed: {e}"));
    }
    let out = curl(&["-H", "Accept: application/vnd.github+json", url])?
        .wait_with_output()
        .map_err(crate::e)?;
    if !out.status.success() {
        return Err("Could not reach the update feed.".into());
    }
    String::from_utf8(out.stdout).map_err(crate::e)
}

/// A manifest's release for `platform`; `None` when it has no build for it.
pub fn parse_manifest(body: &str, platform: &str) -> R<Option<Release>> {
    let m: Manifest =
        crate::json_from_str(body).map_err(|e| format!("The update feed is not valid: {e}"))?;
    let version = m.version.trim().trim_start_matches(['v', 'V']).to_string();
    safe_version(&version)?;
    Ok(m.platforms.get(platform).map(|a| Release {
        version,
        notes: m.notes.clone(),
        url: a.url.clone(),
        sha256: a.sha256.to_ascii_lowercase(),
        size: a.size,
    }))
}

/// The manifest URLs of a GitHub releases list: one per published release that carries [`MANIFEST`].
pub fn manifest_urls(list_body: &str) -> R<Vec<String>> {
    let list: Vec<GhRelease> = crate::json_from_str(list_body)
        .map_err(|e| format!("The update feed is not valid: {e}"))?;
    Ok(list
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease)
        .filter_map(|r| {
            r.assets
                .into_iter()
                .find(|a| a.name == MANIFEST)
                .map(|a| a.browser_download_url)
        })
        .collect())
}

/// Every Nova release in the feed with a build for `platform`, newest first. A release whose manifest cannot be read
/// is left out; an unreadable feed is an error.
pub fn releases(feed_url: &str, platform: &str) -> R<Vec<Release>> {
    let body = get_text(feed_url)?;
    let mut out = Vec::new();
    if body.trim_start().starts_with('[') {
        for url in manifest_urls(&body)? {
            match get_text(&url).and_then(|b| parse_manifest(&b, platform)) {
                Ok(Some(r)) => out.push(r),
                Ok(None) => {}
                Err(e) => eprintln!("update: skipped {url}: {e}"),
            }
        }
    } else {
        out.extend(parse_manifest(&body, platform)?);
    }
    out.sort_by(|a, b| cmp_versions(&b.version, &a.version));
    out.dedup_by(|a, b| cmp_versions(&a.version, &b.version) == std::cmp::Ordering::Equal);
    Ok(out)
}

/// The feed's releases and the newest above `current`.
pub fn check_all(feed_url: &str, current: &str) -> R<Checked> {
    let releases = releases(feed_url, platform())?;
    let newer = releases
        .iter()
        .find(|r| cmp_versions(&r.version, current) == std::cmp::Ordering::Greater)
        .cloned();
    Ok(Checked { releases, newer })
}

/// The newest release above `current`, if any.
pub fn check_against(feed_url: &str, current: &str) -> R<Option<Release>> {
    check_all(feed_url, current).map(|c| c.newer)
}

/// The automatic check: with the switch off it reads nothing and finds nothing.
pub fn auto_check(enabled: bool, feed_url: &str, current: &str) -> R<Option<Checked>> {
    if !enabled {
        return Ok(None);
    }
    check_all(feed_url, current).map(Some)
}

/// `<data dir>/updates`.
pub fn updates_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("updates")
}

fn safe_version(v: &str) -> R<&str> {
    let ok = !v.is_empty()
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'));
    ok.then_some(v)
        .ok_or_else(|| format!("The release version {v:?} is not valid."))
}

fn sha256_file(p: &Path) -> R<(u64, String)> {
    let mut f = std::fs::File::open(p).map_err(crate::e)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut n_total = 0u64;
    loop {
        let n = f.read(&mut buf).map_err(crate::e)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        n_total += n as u64;
    }
    Ok((
        n_total,
        h.finalize().iter().map(|b| format!("{b:02x}")).collect(),
    ))
}

/// Downloads `release` to `<dir>/updates/<version>/`, calling `progress(done, total)` as bytes arrive; once its size and
/// sha256 match the manifest it is unpacked to `<version>/app` and that folder is returned. A mismatched file is removed.
pub fn download(
    release: &Release,
    data_dir: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> R<PathBuf> {
    let dir = updates_dir(data_dir).join(safe_version(&release.version)?);
    std::fs::create_dir_all(&dir).map_err(crate::e)?;
    let name = archive_name(platform());
    let dest = dir.join(&name);
    let part = dir.join(format!("{name}.part"));
    let total = release.size;
    progress(0, total);
    if let Some(src) = file_path(&release.url) {
        let mut from =
            std::fs::File::open(&src).map_err(|e| format!("Could not read the download: {e}"))?;
        let mut to = std::fs::File::create(&part).map_err(crate::e)?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut done = 0u64;
        loop {
            let n = from.read(&mut buf).map_err(crate::e)?;
            if n == 0 {
                break;
            }
            to.write_all(&buf[..n]).map_err(crate::e)?;
            done += n as u64;
            progress(done.min(total), total);
        }
    } else {
        let part_s = part.to_string_lossy().into_owned();
        let mut child = curl(&["-o", &part_s, &release.url])?;
        loop {
            if let Some(st) = child.try_wait().map_err(crate::e)? {
                if !st.success() {
                    let _ = std::fs::remove_file(&part);
                    return Err("The download did not finish. Try again.".into());
                }
                break;
            }
            let done = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            progress(done.min(total), total);
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    let (len, sum) = sha256_file(&part)?;
    if len != release.size {
        let _ = std::fs::remove_file(&part);
        return Err(format!(
            "The download is {len} bytes, the release says {}. It was not kept.",
            release.size
        ));
    }
    if sum != release.sha256 {
        let _ = std::fs::remove_file(&part);
        return Err("The download's checksum does not match the release. It was not kept.".into());
    }
    let _ = std::fs::remove_file(&dest);
    std::fs::rename(&part, &dest).map_err(crate::e)?;
    let app = dir.join("app");
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(&app).map_err(crate::e)?;
    unpack(&dest, &app)?;
    payload(&app)?;
    progress(total, total);
    Ok(app)
}

/// Unpacks a zip with the system's own tool: `ditto` on a Mac (it keeps the bundle's modes), Windows' `tar.exe`.
fn unpack(zip: &Path, into: &Path) -> R<()> {
    let mut c = if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("ditto");
        c.arg("-x").arg("-k").arg(zip).arg(into);
        c
    } else if cfg!(windows) {
        // System32's bsdtar reads zip; a Git for Windows tar earlier on PATH does not.
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let mut c =
            std::process::Command::new(PathBuf::from(root).join("System32").join("tar.exe"));
        c.arg("-xf").arg(zip).arg("-C").arg(into);
        c
    } else {
        let mut c = std::process::Command::new("unzip");
        c.arg("-q").arg(zip).arg("-d").arg(into);
        c
    };
    c.stdin(std::process::Stdio::null());
    sequence_core::process::hide_console(&mut c);
    let out = c
        .output()
        .map_err(|e| format!("Could not unpack the update: {e}"))?;
    if !out.status.success() {
        return Err("Could not unpack the update.".into());
    }
    Ok(())
}

/// What an unpacked release holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Payload {
    /// A Mac's whole `Nova.app`.
    Bundle(PathBuf),
    /// The app's binary and `seqd` (Windows: `sequence.exe`, `seqd.exe`).
    Files(Vec<PathBuf>),
}

const APP_BUNDLE: &str = "Nova.app";

fn exe_name(stem: &str) -> String {
    format!("{stem}{}", std::env::consts::EXE_SUFFIX)
}

/// The unpacked folder's contents, refused unless it is a whole app.
pub fn payload(dir: &Path) -> R<Payload> {
    let bundle = dir.join(APP_BUNDLE);
    let macos = bundle.join("Contents").join("MacOS");
    if macos.join("sequence").is_file() && macos.join("seqd").is_file() {
        return Ok(Payload::Bundle(bundle));
    }
    let files: Vec<PathBuf> = ["sequence", "seqd"]
        .iter()
        .map(|s| dir.join(exe_name(s)))
        .collect();
    if files.iter().all(|f| f.is_file()) {
        return Ok(Payload::Files(files));
    }
    Err("The update is not a whole Nova. It was not kept.".into())
}

/// `<data dir>/updates/pending.txt`.
pub fn pending_file(data_dir: &Path) -> PathBuf {
    updates_dir(data_dir).join("pending.txt")
}

/// Marks an unpacked release to replace the app on its next start.
pub fn stage(data_dir: &Path, unpacked: &Path) -> R<PathBuf> {
    payload(unpacked)
        .map_err(|_| "The downloaded update is missing. Download it again.".to_string())?;
    let f = pending_file(data_dir);
    std::fs::create_dir_all(updates_dir(data_dir)).map_err(crate::e)?;
    std::fs::write(&f, format!("{}\n", unpacked.display())).map_err(crate::e)?;
    Ok(f)
}

/// What `apply_pending` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    /// Nothing was staged.
    Nothing,
    /// The exe at this path is now the staged one; the app should start it again.
    Replaced(PathBuf),
}

/// `<path>.old`.
pub fn old_of(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".old");
    PathBuf::from(s)
}

/// The `Nova.app` (any name ending `.app`) the running exe sits in, when it sits in one.
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let b = exe.parent()?.parent()?.parent()?;
    (exe.parent()?.file_name()? == "MacOS" && b.extension().is_some_and(|e| e == "app"))
        .then(|| b.to_path_buf())
}

fn move_path(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    // Another volume: copy, then remove.
    if from.is_dir() {
        let mut c = std::process::Command::new("ditto");
        c.arg(from).arg(to);
        sequence_core::process::hide_console(&mut c);
        let st = c.status()?;
        if !st.success() {
            return Err(std::io::Error::other("ditto failed"));
        }
        std::fs::remove_dir_all(from)
    } else {
        std::fs::copy(from, to)?;
        std::fs::remove_file(from)
    }
}

fn remove_any(p: &Path) {
    if p.is_dir() {
        let _ = std::fs::remove_dir_all(p);
    } else {
        let _ = std::fs::remove_file(p);
    }
}

/// Puts each `(new, target)` in place, moving what was there to `<target>.old`; on a failure every step taken is undone.
fn swap(pairs: &[(PathBuf, PathBuf)]) -> R<()> {
    for (_, target) in pairs {
        if old_of(target).exists() {
            return Err(format!(
                "{} is still in use; the update waits for the next start.",
                old_of(target).display()
            ));
        }
    }
    let mut done: Vec<&PathBuf> = Vec::new();
    for (new, target) in pairs {
        let old = old_of(target);
        let had = target.exists();
        let step = (if had {
            std::fs::rename(target, &old)
        } else {
            Ok(())
        })
        .and_then(|_| {
            move_path(new, target).inspect_err(|_| {
                if had {
                    let _ = std::fs::rename(&old, target);
                }
            })
        });
        if let Err(e) = step {
            for t in done.into_iter().rev() {
                remove_any(t);
                let _ = std::fs::rename(old_of(t), t);
            }
            return Err(format!("Could not put the update in place: {e}"));
        }
        done.push(target);
    }
    Ok(())
}

/// Runs first on every start: removes the `.old` copies a previous update left (the new app has started), then puts a
/// staged release in place of the install `exe` runs from. On a Mac that is the whole bundle around `exe`; elsewhere
/// the app's binary (whatever its name) and the `seqd` beside it. Running files are renamed (both systems allow it),
/// never deleted.
pub fn apply_pending(data_dir: &Path, exe: &Path) -> R<Applied> {
    let dir = exe.parent().unwrap_or(Path::new("."));
    let bundle = bundle_of(exe);
    match &bundle {
        Some(b) => remove_any(&old_of(b)),
        None => {
            remove_any(&old_of(exe));
            remove_any(&old_of(&dir.join(exe_name("seqd"))));
        }
    }
    let f = pending_file(data_dir);
    let Ok(line) = std::fs::read_to_string(&f) else {
        return Ok(Applied::Nothing);
    };
    let staged = PathBuf::from(line.trim());
    let Ok(found) = payload(&staged) else {
        let _ = std::fs::remove_file(&f);
        return Ok(Applied::Nothing);
    };
    let pairs = match (found, bundle) {
        (Payload::Bundle(new), Some(b)) => vec![(new, b)],
        (Payload::Files(files), None) => files
            .into_iter()
            .map(|new| {
                let is_app = new.file_stem().is_some_and(|s| s == "sequence");
                let target = if is_app {
                    exe.to_path_buf()
                } else {
                    dir.join(new.file_name().unwrap_or_default())
                };
                (new, target)
            })
            .collect(),
        _ => {
            let _ = std::fs::remove_file(&f);
            return Err("The staged update does not fit this install; it was dropped.".into());
        }
    };
    swap(&pairs)?;
    let _ = std::fs::remove_file(&f);
    if let Some(version_dir) = staged
        .parent()
        .filter(|p| p.starts_with(updates_dir(data_dir)))
    {
        let _ = std::fs::remove_dir_all(version_dir);
    }
    Ok(Applied::Replaced(exe.to_path_buf()))
}

/// The relaunched app waits here (at most `limit`) until the app it replaces has let go of the store.
pub fn wait_for_store(store: &Path, guard_id: Option<&str>, limit: Duration) -> bool {
    let until = std::time::Instant::now() + limit;
    loop {
        match crate::instance::claim(store, guard_id) {
            Ok(Some(_)) => return true,
            Ok(None) if std::time::Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(200))
            }
            _ => return false,
        }
    }
}

/// The verbs (docs/redesign/SHELL-API.md, Settings, General, Updates).
impl crate::Api {
    /// Every Nova release for this platform and the newest above `current`, the running app's version (the app's own:
    /// this crate's version is not the app's).
    pub async fn update_check(current: String) -> R<Checked> {
        let url = feed_url();
        crate::rt::spawn_blocking(move || check_all(&url, &current))
            .await
            .map_err(crate::e)?
    }

    /// Downloads, verifies and unpacks `release`, emitting `update://progress` `{version, done, total}`; returns the
    /// unpacked folder.
    pub async fn update_download(&self, release: Release) -> R<String> {
        let events = self.events.clone();
        let data = crate::live::data_dir();
        crate::rt::spawn_blocking(move || {
            let v = release.version.clone();
            download(&release, &data, &mut |done, total| {
                events.emit(
                    "update://progress",
                    serde_json::json!({"version": v, "done": done, "total": total}),
                );
            })
            .map(|p| p.to_string_lossy().into_owned())
        })
        .await
        .map_err(crate::e)?
    }

    /// Stages the unpacked release at `path`: the next start puts it in place.
    pub fn update_restart_later(path: String) -> R<String> {
        stage(&crate::live::data_dir(), Path::new(&path)).map(|p| p.to_string_lossy().into_owned())
    }

    /// Stages the release at `path` and starts the app again with [`RELAUNCH_ENV`] set; the caller quits at once and
    /// the new process puts the release in place as it starts.
    pub fn update_restart_now(path: String) -> R<()> {
        stage(&crate::live::data_dir(), Path::new(&path))?;
        let exe = std::env::current_exe().map_err(crate::e)?;
        let mut c = std::process::Command::new(exe);
        c.args(std::env::args_os().skip(1)).env(RELAUNCH_ENV, "1");
        sequence_core::process::hide_console(&mut c);
        c.spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not start Nova again: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("seq-update-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn url(p: &Path) -> String {
        format!(
            "file:///{}",
            p.to_string_lossy()
                .replace('\\', "/")
                .trim_start_matches('/')
        )
    }
    fn sha(b: &[u8]) -> String {
        Sha256::digest(b)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect()
    }
    /// A whole app for this platform under `dir`, its binaries saying `tag`.
    fn build(dir: &Path, tag: &str) -> PathBuf {
        let root = dir.join(format!("build-{tag}"));
        let _ = std::fs::remove_dir_all(&root);
        let bin = if cfg!(target_os = "macos") {
            root.join(APP_BUNDLE).join("Contents").join("MacOS")
        } else {
            root.clone()
        };
        std::fs::create_dir_all(&bin).unwrap();
        let (app, seqd) = if cfg!(target_os = "macos") {
            ("sequence".to_string(), "seqd".to_string())
        } else {
            (exe_name("sequence"), exe_name("seqd"))
        };
        std::fs::write(bin.join(app), format!("app {tag}")).unwrap();
        std::fs::write(bin.join(seqd), format!("seqd {tag}")).unwrap();
        root
    }
    /// `build`'s app zipped as the release script packs it.
    fn zip(dir: &Path, tag: &str) -> PathBuf {
        let root = build(dir, tag);
        let out = dir.join(format!("{tag}.zip"));
        let _ = std::fs::remove_file(&out);
        let mut c = if cfg!(target_os = "macos") {
            let mut c = std::process::Command::new("ditto");
            c.args(["-c", "-k", "--keepParent"])
                .arg(root.join(APP_BUNDLE))
                .arg(&out);
            c
        } else if cfg!(windows) {
            let mut c = std::process::Command::new(
                PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32\\tar.exe"),
            );
            c.arg("-a")
                .arg("-cf")
                .arg(&out)
                .arg("-C")
                .arg(&root)
                .args([exe_name("sequence"), exe_name("seqd")]);
            c
        } else {
            let mut c = std::process::Command::new("zip");
            c.arg("-qj")
                .arg(&out)
                .arg(root.join("sequence"))
                .arg(root.join("seqd"));
            c
        };
        sequence_core::process::hide_console(&mut c);
        let st = c.status();
        assert!(st.unwrap().success());
        out
    }
    /// A manifest file under `dir` for `version` naming `archive` (with `sum`) for this platform.
    fn manifest(dir: &Path, version: &str, archive: &Path, sum: &str) -> PathBuf {
        let size = std::fs::metadata(archive).map(|m| m.len()).unwrap_or(0);
        let json = serde_json::json!({"version": version, "notes": "Faster start.",
            "platforms": {platform(): {"url": url(archive), "sha256": sum, "size": size},
                          "other-triple": {"url": "file:///none", "sha256": "00", "size": 1}}});
        let f = dir.join(format!("nova-{version}.json"));
        std::fs::write(&f, json.to_string()).unwrap();
        f
    }
    /// A GitHub releases list under `dir`: each entry a tag and its assets (name, file).
    fn list(dir: &Path, entries: &[(&str, Vec<(&str, PathBuf)>)]) -> String {
        let body: Vec<_> = entries
            .iter()
            .map(|(tag, assets)| {
                serde_json::json!({"tag_name": tag, "name": tag, "draft": false, "prerelease": false,
                "assets": assets.iter().map(|(n, p)| serde_json::json!({"name": n, "browser_download_url": url(p)})).collect::<Vec<_>>()})
            })
            .collect();
        let f = dir.join("releases.json");
        std::fs::write(&f, serde_json::Value::Array(body).to_string()).unwrap();
        url(&f)
    }

    #[test]
    fn a_person_two_releases_behind_is_offered_the_newest_one() {
        // "if you skip two updates you could update to the most up-to-date one": the feed's order does not matter,
        // the newest release above the running one is offered, and its alert shows even after Later on an older one.
        let d = tmp("skip");
        let a = zip(&d, "023");
        let s = sha(&std::fs::read(&a).unwrap());
        let (m021, m022, m023) = (
            manifest(&d, "0.2.1", &a, &s),
            manifest(&d, "0.2.2", &a, &s),
            manifest(&d, "0.2.3", &a, &s),
        );
        let feed = list(
            &d,
            &[
                ("v0.2.2", vec![("nova.json", m022)]),
                ("v0.2.3", vec![("nova.json", m023)]),
                ("v0.2.1", vec![("nova.json", m021)]),
            ],
        );
        for current in ["0.2.0", "0.2.1", "0.2.2"] {
            let r = check_against(&feed, current)
                .unwrap()
                .expect("a newer release");
            assert_eq!(
                r.version, "0.2.3",
                "from {current}, the newest release is offered"
            );
        }
        assert!(
            check_against(&feed, "0.2.3").unwrap().is_none(),
            "the newest is up to date"
        );
        assert!(
            should_alert("0.2.3", Some("0.2.1")),
            "Later on 0.2.1 does not hide 0.2.3"
        );
    }

    #[test]
    fn a_nova_release_is_found_and_an_old_sequence_release_is_ignored() {
        let d = tmp("found");
        let a = zip(&d, "021");
        let m021 = manifest(&d, "0.2.1", &a, &sha(&std::fs::read(&a).unwrap()));
        let m020 = manifest(&d, "v0.2.0", &a, "00");
        let junk = d.join("SHASUMS256.txt");
        std::fs::write(&junk, "x").unwrap();
        // naidx0/nova today: "Sequence v0.1.8.4" and v0.1.0 without nova.json; their tags sort above nothing of ours.
        let feed = list(
            &d,
            &[
                (
                    "v0.2.1",
                    vec![("nova.json", m021), ("Nova-x.zip", a.clone())],
                ),
                (
                    "v9.9.9",
                    vec![
                        ("SHASUMS256.txt", junk.clone()),
                        ("Sequence-9.9.9-win.zip", a.clone()),
                    ],
                ),
                ("v0.1.8.4", vec![("SHASUMS256.txt", junk)]),
                ("v0.2.0", vec![("nova.json", m020)]),
            ],
        );
        let c = check_all(&feed, "0.2.0").unwrap();
        let versions: Vec<&str> = c.releases.iter().map(|r| r.version.as_str()).collect();
        assert_eq!(
            versions,
            ["0.2.1", "0.2.0"],
            "only releases with nova.json, newest first"
        );
        let r = c.newer.expect("0.2.1 is above 0.2.0");
        assert_eq!(
            (r.version.as_str(), r.notes.as_str(), r.url.clone()),
            ("0.2.1", "Faster start.", url(&a))
        );
        assert!(
            check_against(&feed, "0.2.1").unwrap().is_none(),
            "the same version is up to date"
        );
        assert!(
            check_against(&feed, "0.10.0").unwrap().is_none(),
            "an older release is not an update"
        );
        assert!(
            check_against(&url(&d.join("missing.json")), "0.2.0").is_err(),
            "an unreadable feed is no update"
        );
        assert_eq!(
            UpdateState::from_check("0.2.0", Some(r.clone())),
            UpdateState::Available {
                current: "0.2.0".into(),
                release: r
            }
        );
    }

    #[test]
    fn a_release_list_without_any_manifest_has_no_update() {
        let d = tmp("none");
        let junk = d.join("SHASUMS256.txt");
        std::fs::write(&junk, "x").unwrap();
        let feed = list(
            &d,
            &[
                ("v0.1.8.4", vec![("SHASUMS256.txt", junk.clone())]),
                ("v0.1.0", vec![("Sequence.Setup.0.1.0.exe", junk)]),
            ],
        );
        assert_eq!(check_all(&feed, "0.2.0").unwrap(), Checked::default());
    }

    #[test]
    fn versions_compare_as_semver_not_as_strings() {
        use std::cmp::Ordering::*;
        assert_eq!(cmp_versions("0.10.0", "0.9.1"), Greater);
        assert_eq!(cmp_versions("0.2.0", "0.1.8.4"), Greater);
        assert_eq!(cmp_versions("1.0.0-rc.1", "1.0.0"), Less);
        assert_eq!(cmp_versions("v0.2.0", "0.2.0"), Equal);
        assert!("0.10.0" < "0.9.1", "string order would get this wrong");
    }

    #[test]
    fn a_bad_checksum_or_size_is_refused_and_not_kept() {
        let d = tmp("badsha");
        let a = zip(&d, "x");
        let feed = url(&manifest(&d, "9.0.0", &a, &sha(b"other")));
        let r = check_against(&feed, "0.2.0").unwrap().unwrap();
        let data = d.join("data");
        let err = download(&r, &data, &mut |_, _| {}).unwrap_err();
        assert!(err.contains("checksum"), "{err}");
        let v = updates_dir(&data).join("9.0.0");
        assert!(!v.join(archive_name(platform())).exists() && !v.join("app").exists());
        let mut short = r.clone();
        short.sha256 = sha(&std::fs::read(&a).unwrap());
        short.size = 99;
        assert!(download(&short, &data, &mut |_, _| {})
            .unwrap_err()
            .contains("bytes"));
    }

    #[test]
    fn the_alert_shows_once_per_version() {
        assert!(should_alert("0.2.1", None), "the first version found");
        assert!(
            !should_alert("0.2.1", Some("0.2.1")),
            "Later hides it until the next version"
        );
        assert!(!should_alert("0.2.0", Some("0.2.1")));
        assert!(
            should_alert("0.10.0", Some("0.9.0")),
            "the next version shows again"
        );
    }

    #[test]
    fn the_auto_check_switch_stops_the_check() {
        let d = tmp("auto");
        let missing = url(&d.join("no-such-feed.json"));
        assert_eq!(
            auto_check(false, &missing, "0.2.0"),
            Ok(None),
            "off: the feed is not read at all"
        );
        assert!(
            auto_check(true, &missing, "0.2.0").is_err(),
            "on: the same feed is read (and fails)"
        );
        let a = zip(&d, "a");
        let feed = url(&manifest(
            &d,
            "0.3.0",
            &a,
            &sha(&std::fs::read(&a).unwrap()),
        ));
        assert_eq!(auto_check(false, &feed, "0.2.0"), Ok(None));
        assert_eq!(
            auto_check(true, &feed, "0.2.0")
                .unwrap()
                .unwrap()
                .newer
                .unwrap()
                .version,
            "0.3.0"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_update_replaces_the_app_wherever_it_lives_and_keeps_the_old_one() {
        let d = tmp("mac");
        let a = zip(&d, "new");
        let feed = url(&manifest(
            &d,
            "9.0.0",
            &a,
            &sha(&std::fs::read(&a).unwrap()),
        ));
        let r = check_against(&feed, "0.2.0").unwrap().unwrap();
        let data = d.join("data");
        let mut seen = Vec::new();
        let unpacked = download(&r, &data, &mut |done, total| seen.push((done, total))).unwrap();
        assert_eq!(seen.last(), Some(&(r.size, r.size)));
        assert!(matches!(payload(&unpacked), Ok(Payload::Bundle(_))));

        // Installed somewhere other than ~/Applications.
        let installed = build(&d.join("Somewhere Else"), "old").join(APP_BUNDLE);
        let exe = installed.join("Contents/MacOS/sequence");
        assert_eq!(bundle_of(&exe), Some(installed.clone()));
        assert_eq!(
            apply_pending(&data, &exe).unwrap(),
            Applied::Nothing,
            "nothing staged yet"
        );
        let pending = stage(&data, &unpacked).unwrap();
        assert_eq!(
            apply_pending(&data, &exe).unwrap(),
            Applied::Replaced(exe.clone())
        );
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "app new");
        assert_eq!(
            std::fs::read_to_string(installed.join("Contents/MacOS/seqd")).unwrap(),
            "seqd new"
        );
        assert_eq!(
            std::fs::read_to_string(old_of(&installed).join("Contents/MacOS/sequence")).unwrap(),
            "app old",
            "the old app is kept"
        );
        assert!(!pending.exists() && !updates_dir(&data).join("9.0.0").exists());

        assert_eq!(apply_pending(&data, &exe).unwrap(), Applied::Nothing);
        assert!(
            !old_of(&installed).exists(),
            "the new app's start removes the old one"
        );
    }

    #[test]
    fn a_windows_update_swaps_the_app_and_seqd_and_keeps_both_old_ones() {
        let d = tmp("files");
        let new = d.join("app");
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join(exe_name("sequence")), "app new").unwrap();
        std::fs::write(new.join(exe_name("seqd")), "seqd new").unwrap();
        let data = d.join("data");
        let install = d.join("Programs").join("SequenceNova");
        std::fs::create_dir_all(&install).unwrap();
        // The running exe keeps whatever name it was installed under.
        let exe = install.join(exe_name("sequence"));
        std::fs::write(&exe, "app old").unwrap();
        std::fs::write(install.join(exe_name("seqd")), "seqd old").unwrap();
        stage(&data, &new).unwrap();
        assert_eq!(
            apply_pending(&data, &exe).unwrap(),
            Applied::Replaced(exe.clone())
        );
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "app new");
        assert_eq!(
            std::fs::read_to_string(install.join(exe_name("seqd"))).unwrap(),
            "seqd new"
        );
        assert_eq!(std::fs::read_to_string(old_of(&exe)).unwrap(), "app old");
        assert_eq!(
            std::fs::read_to_string(old_of(&install.join(exe_name("seqd")))).unwrap(),
            "seqd old"
        );
        assert_eq!(apply_pending(&data, &exe).unwrap(), Applied::Nothing);
        assert!(
            !old_of(&exe).exists() && !old_of(&install.join(exe_name("seqd"))).exists(),
            "the start after removes both .old"
        );
    }

    #[test]
    fn swap_undoes_the_steps_it_took_when_a_later_one_fails() {
        let d = tmp("undo");
        let (a, b) = (d.join("a"), d.join("b"));
        std::fs::write(&a, "a old").unwrap();
        std::fs::write(&b, "b old").unwrap();
        let na = d.join("na");
        std::fs::write(&na, "a new").unwrap();
        let missing = d.join("nb-missing");
        assert!(swap(&[(na.clone(), a.clone()), (missing, b.clone())]).is_err());
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "a old");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "b old");
        assert!(!old_of(&a).exists() && !old_of(&b).exists());
    }

    #[test]
    fn the_feed_is_the_nova_releases_list_and_a_half_download_is_not_staged() {
        assert_eq!(
            DEFAULT_FEED,
            "https://api.github.com/repos/naidx0/nova/releases"
        );
        assert!(!DEFAULT_FEED.contains("trysequence"));
        assert_eq!(
            (STARTUP_DELAY.as_secs(), POLL_EVERY.as_secs()),
            (15, 4 * 60 * 60)
        );
        assert!(stage(&tmp("stage"), Path::new("/no/such/app")).is_err());
    }
}
