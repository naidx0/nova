//! The app updating itself from the Nova releases on GitHub (naidx0/nova).
//!
//! The feed is that repo's releases list ([`DEFAULT_FEED`], unauthenticated; `SEQUENCE_UPDATE_FEED` points it at a
//! mirror or a test's `file://` copy). A release counts as Nova only when it carries a [`MANIFEST`] asset
//! (`{version, notes, platforms: {<target triple>: {url, sha256, size}}}`); every other release is ignored, whatever its
//! tag. A feed URL that answers with one manifest object instead of a list is read as that one release.
//!
//! A manifest counts only when one of [`RELEASE_KEYS`] signed [`SIGNED_PREFIX`] and its exact bytes; the signature is
//! the release's own [`SIGNATURE`] asset (beside a one-manifest feed: `<feed>.sig`), checked before the bytes are read
//! (docs/SIGNING.md). Any release that fails, except one tagged before [`FIRST_SIGNED`], makes the whole check
//! [`REFUSED`]: it offers nothing, what a refused feed verified before is forgotten, and an update staged is withdrawn.
//!
//! `download` saves this platform's archive (`Nova-<triple>.zip`) under `<data dir>/updates/<version>/`, refuses one
//! whose size or sha256 differs from the manifest, and unpacks it beside it. `stage` writes `<data dir>/updates/
//! pending.txt` ([`STAGED`], the version, the key that verified it, the unpacked folder). On the next start, before
//! anything else, `apply_pending` puts it in place of the running install, only when the starting build lists that key
//! and the version is above its own (anything else is dropped): the whole `Nova.app` on a Mac (wherever it lives),
//! `sequence.exe` and `seqd.exe` on Windows. What it replaced is kept as `<name>.old` until the new app starts, which removes it.
//!
//! A `file://` URL is read from disk; anything else goes through the system `curl` (as `seq_clis::CurlHttp` does: no TLS
//! in our binary).
use crate::R;
use ed25519_dalek::{Signature, VerifyingKey};
use sequence_core::sync::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{MutexGuard, PoisonError};
use std::time::Duration;

/// The Nova releases list: public, read without a token.
pub const DEFAULT_FEED: &str = "https://api.github.com/repos/naidx0/nova/releases";
/// The asset that makes a release a Nova release.
pub const MANIFEST: &str = "nova.json";
/// The release asset beside [`MANIFEST`]: its ed25519 signature as 128 hex characters (`scripts/release.mjs`).
pub const SIGNATURE: &str = "nova.json.sig";
/// What a release key signs: this line, then the manifest's bytes, so the key signs nothing that means something else.
pub const SIGNED_PREFIX: &[u8] = b"nova-release-manifest-v1\n";
/// The archive a download keeps beside its manifest and signature, in its own tree.
const ARCHIVE: &str = "release.zip";
/// The public keys (hex) whose signature makes a manifest Nova's. Rotation lists the old and the new key for a release
/// signed by the old one (docs/SIGNING.md).
pub const RELEASE_KEYS: &[&str] =
    &["685b4b4a2295300866d2088ab5897988487f585b9da27a5c03cc6cf742339f22"];
/// The first release published signed: an older release that does not verify is history, dropped without a word.
pub const FIRST_SIGNED: &str = "0.2.3";
/// The one sentence for a check that found a release it could not verify.
pub const REFUSED: &str = "Nova found an update it could not verify, so it was not downloaded.";
const MISSING: &str = "The downloaded update is missing. Download it again.";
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
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
    tag_name: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}
#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// What a check found: every Nova release for this platform, newest first, and the newest above the running app; or,
/// when a release did not verify, [`REFUSED`] and nothing else.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Checked {
    pub releases: Vec<Release>,
    pub newer: Option<Release>,
    pub refused: Option<&'static str>,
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
    /// [`REFUSED`] and Check now: no version, nothing offered.
    Refused,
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

    /// The card's state after a check, a refusal first.
    pub fn from_checked(current: &str, c: &Checked) -> Self {
        match c.refused {
            Some(_) => UpdateState::Refused,
            None => Self::from_check(current, c.newer.clone()),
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

/// Said when a debug profile would ask another machine (`seq_clis::remote_refused`): curl is never started for it.
const OFF_MACHINE: &str = "A test profile asks no other machine.";

fn curl(args: &[&str], url: &str) -> R<std::process::Child> {
    if seq_clis::remote_refused(url) {
        return Err(OFF_MACHINE.into());
    }
    let mut c = std::process::Command::new("curl");
    c.args(["-fsSL", "--max-time", "600"]).args(args).arg(url);
    c.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    sequence_core::process::hide_console(&mut c);
    c.spawn().map_err(|e| format!("Could not start curl: {e}"))
}

fn get_bytes(url: &str) -> R<Vec<u8>> {
    if let Some(p) = file_path(url) {
        return std::fs::read(&p).map_err(|e| format!("Could not read the update feed: {e}"));
    }
    let out = curl(&["-H", "Accept: application/vnd.github+json"], url)?
        .wait_with_output()
        .map_err(crate::e)?;
    if !out.status.success() {
        return Err("Could not reach the update feed.".into());
    }
    Ok(out.stdout)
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

/// A release key from its hex: a valid curve point of full order, else `None`.
pub fn release_key(hex: &str) -> Option<VerifyingKey> {
    unhex::<32>(hex)
        .and_then(|b| VerifyingKey::from_bytes(&b).ok())
        .filter(|k| !k.is_weak())
}

fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    let s = s.as_bytes();
    if s.len() != 2 * N || !s.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut out = [0u8; N];
    for (o, [h, l]) in out.iter_mut().zip(s.as_chunks::<2>().0) {
        *o = ((*h as char).to_digit(16)? * 16 + (*l as char).to_digit(16)?) as u8;
    }
    Some(out)
}

/// Which of `keys` signed [`SIGNED_PREFIX`] and `manifest` as `sig` (a [`SIGNATURE`] file: 128 hex characters).
fn signer<'k>(manifest: &[u8], sig: &[u8], keys: &[&'k str]) -> Option<&'k str> {
    let sig = std::str::from_utf8(sig)
        .ok()
        .and_then(|s| unhex::<64>(s.trim()))?;
    let sig = Signature::from_bytes(&sig);
    let signed = [SIGNED_PREFIX, manifest].concat();
    keys.iter()
        .copied()
        .find(|k| release_key(k).is_some_and(|k| k.verify_strict(&signed, &sig).is_ok()))
}

/// Whether `sig` is one of `keys` signing `manifest`. No key, no pass.
pub fn verify_manifest(manifest: &[u8], sig: &[u8], keys: &[&str]) -> bool {
    signer(manifest, sig, keys).is_some()
}

/// What verified a release: the listed key, and the manifest bytes and signature it verified, which a download keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
struct Proof {
    key: String,
    manifest: Vec<u8>,
    sig: Vec<u8>,
}

/// A release and what verified its manifest.
type Signed = (Release, Proof);

/// A manifest's release once its signature verified; any failure is an error.
fn verified(manifest: &[u8], sig: &[u8], platform: &str, keys: &[&str]) -> R<Option<Signed>> {
    let key = signer(manifest, sig, keys).ok_or("its signature is not a release key's")?;
    let r = parse_manifest(std::str::from_utf8(manifest).map_err(crate::e)?, platform)?;
    let proof = Proof {
        key: key.to_string(),
        manifest: manifest.to_vec(),
        sig: sig.to_vec(),
    };
    Ok(r.map(|r| (r, proof)))
}

/// One published release of a GitHub releases list that carries [`MANIFEST`]: its tag and its own assets' URLs.
struct Listed {
    tag: String,
    manifest: String,
    sig: Option<String>,
}

fn listed(list_body: &[u8]) -> R<Vec<Listed>> {
    let list: Vec<GhRelease> = crate::json_from_slice(list_body)
        .map_err(|e| format!("The update feed is not valid: {e}"))?;
    Ok(list
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease)
        .filter_map(|r| {
            let url = |n: &str| {
                r.assets
                    .iter()
                    .find(|a| a.name == n)
                    .map(|a| a.browser_download_url.clone())
            };
            Some(Listed {
                manifest: url(MANIFEST)?,
                sig: url(SIGNATURE),
                tag: r.tag_name,
            })
        })
        .collect())
}

/// A release tagged with a whole version (`v0.2.1`: three numbers, no leading zero) below `first`, the first signed
/// version. Any other tag is not.
fn history(tag: &str, first: &str) -> bool {
    let v = tag.strip_prefix('v').unwrap_or(tag);
    let parts: Vec<&str> = v.split('.').collect();
    let whole = parts.len() == 3
        && parts.iter().all(|p| {
            p.bytes().all(|b| b.is_ascii_digit())
                && p.parse::<u64>().is_ok()
                && (p.len() == 1 || !p.starts_with('0'))
        });
    whole && cmp_versions(v, first) == std::cmp::Ordering::Less
}

/// The feed's verified releases for `platform`, newest first, and whether any other release failed to verify. An
/// unreadable feed is an error.
fn read_feed(feed_url: &str, platform: &str, keys: &[&str], first: &str) -> R<(Vec<Signed>, bool)> {
    let body = get_bytes(feed_url)?;
    let mut out = Vec::new();
    let mut refused = false;
    if body.trim_ascii_start().starts_with(b"[") {
        for l in listed(&body)? {
            let got = l
                .sig
                .ok_or_else(|| format!("it has no {SIGNATURE}"))
                .and_then(|sig| {
                    verified(&get_bytes(&l.manifest)?, &get_bytes(&sig)?, platform, keys)
                });
            match got {
                Ok(r) => out.extend(r),
                Err(_) if history(&l.tag, first) => {}
                Err(e) => {
                    eprintln!("update: refused {}: {e}", l.manifest);
                    refused = true;
                }
            }
        }
    } else {
        match get_bytes(&format!("{feed_url}.sig"))
            .and_then(|sig| verified(&body, &sig, platform, keys))
        {
            Ok(r) => out.extend(r),
            Err(e) => {
                eprintln!("update: refused {feed_url}: {e}");
                refused = true;
            }
        }
    }
    out.sort_by(|(a, _), (b, _)| cmp_versions(&b.version, &a.version));
    out.dedup_by(|(a, _), (b, _)| {
        cmp_versions(&a.version, &b.version) == std::cmp::Ordering::Equal
    });
    Ok((out, refused))
}

/// The staged update in this process, with no disk, network or lock: for each feed, the newest check to answer (newest
/// by when it began), whether it refused and the releases it verified with their keys ([`download`] takes no other);
/// and what [`download`] unpacked ([`stage`] takes only a folder whose release is still verified). `update/model.rs`
/// walks it through every order of events.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
struct Core {
    verified: BTreeMap<String, (u64, bool, Vec<Signed>)>,
    unpacked: Vec<(Release, PathBuf)>,
}

/// What happens to [`Core`].
#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    /// The check of this feed that began `n`th read these verified releases and whether any other release failed.
    Checked {
        feed: String,
        n: u64,
        signed: Vec<Signed>,
        refused: bool,
    },
    /// A download of this release is asked, before a byte moves.
    Download(Release),
    /// Its bytes are in, checked and unpacked to this folder.
    Downloaded(Release, PathBuf),
    /// Later or Restart now on this folder.
    Stage(PathBuf),
    /// This tree was withdrawn or replaced: it is never staged again.
    Retired(PathBuf),
}

/// What the caller of [`step`] does.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Effect {
    /// Remove the marker: a refused check withdraws the staged update.
    Withdraw,
    /// Stop with this sentence.
    Refuse(&'static str),
    /// Write the marker: this folder, its version, the key that verified it.
    Mark {
        folder: PathBuf,
        version: String,
        key: String,
    },
}

impl Core {
    fn proof_of(&self, r: &Release) -> Option<&Proof> {
        self.verified
            .values()
            .flat_map(|(_, _, s)| s)
            .find(|(v, _)| v == r)
            .map(|(_, p)| p)
    }
    fn signed_by(&self, r: &Release) -> Option<String> {
        self.proof_of(r).map(|p| p.key.clone())
    }
}

/// [`Core`]'s one transition.
fn step(core: &Core, event: Event) -> (Core, Vec<Effect>) {
    let mut next = core.clone();
    let effects = match event {
        Event::Checked { feed, n, .. } if core.verified.get(&feed).is_some_and(|a| a.0 > n) => {
            Vec::new()
        }
        Event::Checked {
            feed,
            n,
            signed,
            refused,
        } => {
            let signed = if refused { Vec::new() } else { signed };
            next.verified.insert(feed, (n, refused, signed));
            if refused {
                vec![Effect::Withdraw]
            } else {
                Vec::new()
            }
        }
        Event::Download(r) | Event::Downloaded(r, _) if core.signed_by(&r).is_none() => {
            vec![Effect::Refuse(REFUSED)]
        }
        Event::Download(_) => Vec::new(),
        Event::Downloaded(r, folder) => {
            next.unpacked.push((r, folder));
            Vec::new()
        }
        Event::Stage(folder) => {
            let found = core
                .unpacked
                .iter()
                .filter(|(_, p)| *p == folder)
                .find_map(|(r, _)| Some((r.version.clone(), core.signed_by(r)?)));
            match found {
                Some((version, key)) => vec![Effect::Mark {
                    folder,
                    version,
                    key,
                }],
                None => vec![Effect::Refuse(MISSING)],
            }
        }
        Event::Retired(tree) => {
            next.unpacked.retain(|(_, p)| *p != tree);
            Vec::new()
        }
    };
    (next, effects)
}

static CORE: Mutex<Core> = Mutex::new(Core {
    verified: BTreeMap::new(),
    unpacked: Vec::new(),
});

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Steps [`CORE`] and runs `then` on it and the effects while the lock is held.
fn stepped<T>(event: Event, then: impl FnOnce(&mut Core, Vec<Effect>) -> T) -> T {
    let mut core = held(&CORE);
    let (next, effects) = step(&core, event);
    *core = next;
    then(&mut core, effects)
}

/// Steps [`Event::Retired`] for `tree`, the lock already held.
fn retire(core: &mut Core, tree: PathBuf) {
    *core = step(core, Event::Retired(tree)).0;
}

/// Each check's place in the order checks began.
static CHECKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// `Err` for a [`Effect::Refuse`] among `effects`.
fn refusal(effects: &[Effect]) -> R<()> {
    effects.iter().try_for_each(|e| match e {
        Effect::Refuse(s) => Err(s.to_string()),
        _ => Ok(()),
    })
}

/// The feed's releases that `keys` verify and the newest above `current`; [`REFUSED`] alone when any other release
/// failed, unless its tag is a version before `first`. What this check verified replaces what the feed's last one did,
/// unless a check that began after it answered first: then it answers what that one found.
pub fn check_with(feed_url: &str, current: &str, keys: &[&str], first: &str) -> R<Checked> {
    check_in(feed_url, current, keys, first, None)
}

/// A check; with `withdraw_in`, a refusal withdraws what that data folder staged before the lock lets go.
fn check_in(
    feed_url: &str,
    current: &str,
    keys: &[&str],
    first: &str,
    withdraw_in: Option<&Path>,
) -> R<Checked> {
    let n = CHECKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (signed, refused) = read_feed(feed_url, platform(), keys, first)?;
    seam("read");
    let feed = feed_url.to_string();
    let event = Event::Checked {
        feed: feed.clone(),
        n,
        signed,
        refused,
    };
    let (refused, releases, withdrawn) = stepped(event, |core, effects| {
        let (_, refused, signed) = &core.verified[&feed];
        let (refused, releases): (bool, Vec<Release>) =
            (*refused, signed.iter().map(|(r, _)| r.clone()).collect());
        let withdrawn = match withdraw_in.filter(|_| effects.contains(&Effect::Withdraw)) {
            Some(data_dir) => {
                seam("withdraw");
                let tree = marked_tree(data_dir);
                let done = unmark(data_dir);
                if let Some(t) = tree.filter(|_| done.is_ok()) {
                    retire(core, t);
                }
                done
            }
            None => Ok(()),
        };
        (refused, releases, withdrawn)
    });
    withdrawn?;
    let newer = releases
        .iter()
        .find(|r| cmp_versions(&r.version, current) == std::cmp::Ordering::Greater)
        .cloned();
    let checked = Checked {
        releases,
        newer,
        refused: refused.then_some(REFUSED),
    };
    Ok(checked)
}

/// [`check_with`] Nova's [`RELEASE_KEYS`] and [`FIRST_SIGNED`]. A refusal also withdraws the update `data_dir` has
/// staged, in the same step, so the next start keeps the running version; [`UNWITHDRAWN`] when it could not.
pub fn check_all(feed_url: &str, current: &str, data_dir: &Path) -> R<Checked> {
    check_in(
        feed_url,
        current,
        RELEASE_KEYS,
        FIRST_SIGNED,
        Some(data_dir),
    )
}

/// The automatic check: with the switch off it reads nothing and finds nothing.
pub fn auto_check(
    enabled: bool,
    feed_url: &str,
    current: &str,
    data_dir: &Path,
) -> R<Option<Checked>> {
    if !enabled {
        return Ok(None);
    }
    check_all(feed_url, current, data_dir).map(Some)
}

/// `<data dir>/updates`.
pub fn updates_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("updates")
}

fn safe_version(v: &str) -> R<&str> {
    let ok = !v.is_empty()
        && v.chars().any(|c| c != '.')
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
/// sha256 match the manifest it is unpacked into a folder of its own, `<version>/<n>`, that no other download or marker
/// holds, and that folder is returned. A mismatched file, or a tree refused once the bytes are in, is removed.
/// A release the verifier did not produce in this process, or a refused check has forgotten since, is [`REFUSED`]
/// before a byte moves and again once the bytes are in.
pub fn download(
    release: &Release,
    data_dir: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> R<PathBuf> {
    let proof = stepped(Event::Download(release.clone()), |core, e| {
        refusal(&e).map(|_| core.proof_of(release).cloned().unwrap_or_default())
    })?;
    let app = fetch(release, &proof, data_dir, progress)?;
    stepped(Event::Downloaded(release.clone(), app.clone()), |_, e| {
        refusal(&e)
    })
    .inspect_err(|_| discard(&app))?;
    Ok(app)
}

fn fetch(
    release: &Release,
    proof: &Proof,
    data_dir: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> R<PathBuf> {
    let up = updates_dir(data_dir);
    std::fs::create_dir_all(&up).map_err(crate::e)?;
    real(&up)?;
    let dir = up.join(safe_version(&release.version)?);
    let _ = std::fs::create_dir(&dir);
    real(&dir)?;
    let into = claim(&dir)?;
    let part = into.with_extension("part");
    let got = fetch_into(release, proof, &part, &into, progress);
    let _ = std::fs::remove_file(&part);
    if got.is_err() {
        discard(&into);
    }
    got.map(|_| into)
}

/// A new folder under `dir`, made here under a number this process never handed out: no other download, marker or
/// window holds it.
fn claim(dir: &Path) -> R<PathBuf> {
    loop {
        let n = TREES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let p = dir.join(n.to_string());
        match std::fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(crate::e(e)),
        }
    }
}

/// The numbers [`claim`] has handed out in this process: a path that named one download never names another.
static TREES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A new file at `p`, never one already there or a link.
fn new_file(p: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)
}

/// Removes a tree [`fetch`] made, and its `<version>` folder once that is empty.
fn discard(tree: &Path) {
    let _ = std::fs::remove_dir_all(tree);
    if let Some(v) = tree.parent() {
        let _ = std::fs::remove_dir(v);
    }
}

fn fetch_into(
    release: &Release,
    proof: &Proof,
    part: &Path,
    into: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> R<()> {
    let total = release.size;
    progress(0, total);
    if let Some(src) = file_path(&release.url) {
        let mut from =
            std::fs::File::open(&src).map_err(|e| format!("Could not read the download: {e}"))?;
        let mut to = new_file(part).map_err(crate::e)?;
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
        if seq_clis::remote_refused(&release.url) {
            return Err(OFF_MACHINE.into());
        }
        // seq-clis' download reads curl's output through a pipe, so curl ends when this process does.
        use seq_clis::BinaryHttp;
        let never = std::sync::atomic::AtomicBool::new(false);
        seq_clis::CurlHttp
            .download(
                &release.url,
                part,
                total,
                Duration::from_secs(600),
                &never,
                &mut |done| progress(done.min(total), total),
            )
            .map_err(|_| "The download did not finish. Try again.".to_string())?;
    }
    let (len, sum) = sha256_file(part)?;
    if len != release.size {
        return Err(format!(
            "The download is {len} bytes, the release says {}. It was not kept.",
            release.size
        ));
    }
    if sum != release.sha256 {
        return Err("The download's checksum does not match the release. It was not kept.".into());
    }
    #[cfg(test)]
    tests::unpacking(into);
    // Unpacked once to refuse a broken archive before Ready; that copy goes, and the start unpacks its own.
    let check = into.join("check");
    let whole = std::fs::create_dir(&check)
        .map_err(crate::e)
        .and_then(|_| unpack(part, &check))
        .and_then(|_| payload(&check).map(|_| ()));
    let _ = std::fs::remove_dir_all(&check);
    whole?;
    // What a start verifies again: the manifest and signature the check verified, and the archive they name.
    for (name, bytes) in [(MANIFEST, &proof.manifest), (SIGNATURE, &proof.sig)] {
        new_file(&into.join(name))
            .and_then(|mut f| f.write_all(bytes))
            .map_err(crate::e)?;
    }
    std::fs::rename(part, into.join(ARCHIVE)).map_err(crate::e)?;
    progress(total, total);
    Ok(())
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

/// Where a test runs its hook, named by `at`: `read` (a check between its read and its answer), `stage` (a stage
/// between its check and its write), `withdraw` (a refusal between its answer and its withdrawal), `mark` (a stage
/// between its new marker and the old folder's removal), `unmark` (between the marker's removal and its folder's).
fn seam(_at: &str) {
    #[cfg(test)]
    tests::hook(_at);
}

/// Marks an unpacked release to replace the app on its next start: only a folder [`download`] returned whose release
/// is still verified. The check and the write hold [`CORE`], so a refusal comes wholly before or after them.
pub fn stage(data_dir: &Path, unpacked: &Path) -> R<PathBuf> {
    stepped(Event::Stage(unpacked.to_path_buf()), |core, effects| {
        refusal(&effects)?;
        seam("stage");
        let Some(Effect::Mark {
            folder,
            version,
            key,
        }) = effects.into_iter().next()
        else {
            return Err(MISSING.into());
        };
        let old = marked_tree(data_dir);
        let f = mark_pending(data_dir, &folder, &version, &key)?;
        if let Some(old) = old.filter(|o| *o != folder) {
            retire(core, old);
        }
        refused::clear(data_dir);
        Ok(f)
    })
}

/// `Ok` when `tree` holds what a start verifies: the archive, its manifest and signature. [`MISSING`] otherwise.
fn kept(tree: &Path) -> R<()> {
    [ARCHIVE, MANIFEST, SIGNATURE]
        .iter()
        .all(|f| tree.join(f).is_file())
        .then_some(())
        .ok_or_else(|| MISSING.to_string())
}

/// The app a start puts in place from the staged `tree`, unpacked afresh into `<tree>/start` from its archive: only
/// when the manifest beside it is signed by one of the starting build's `keys` (never a key the marker or the tree
/// names), by the marker's `key`, for the marker's `version`, and gives the archive's size and sha256.
/// [`UNVERIFIED`] otherwise.
fn unpacked_at_start(tree: &Path, version: &str, key: &str, keys: &[&str]) -> R<Payload> {
    unpack_verified(tree, keys, "start", |r, k| r.version == version && k == key).map(|(p, _)| p)
}

/// `tree`'s archive unpacked into `<tree>/<name>`, only when one of `keys` signed the manifest beside it, `fits` its
/// release and signing key, and the archive's size and sha256 are the manifest's. [`UNVERIFIED`] otherwise, with
/// nothing unpacked left behind.
fn unpack_verified(
    tree: &Path,
    keys: &[&str],
    name: &str,
    fits: impl Fn(&Release, &str) -> bool,
) -> R<(Payload, PathBuf)> {
    let unverified = || UNVERIFIED.to_string();
    let into = tree.join(name);
    remove_any(&into);
    let read = |n: &str| std::fs::read(tree.join(n)).map_err(|_| unverified());
    let (manifest, sig) = (read(MANIFEST)?, read(SIGNATURE)?);
    let (r, proof) = verified(&manifest, &sig, platform(), keys)
        .ok()
        .flatten()
        .ok_or_else(unverified)?;
    let (len, sum) = sha256_file(&tree.join(ARCHIVE)).map_err(|_| unverified())?;
    if !fits(&r, &proof.key) || len != r.size || sum != r.sha256 {
        return Err(unverified());
    }
    std::fs::create_dir(&into).map_err(crate::e)?;
    unpack(&tree.join(ARCHIVE), &into)?;
    payload(&into).map(|p| (p, into))
}

/// What the desktop host swaps in: the tree [`download`] kept for `version` (`updates/<version>/<n>`, real folders,
/// no link), verified again from its own bytes against [`RELEASE_KEYS`] and unpacked afresh into `<tree>/install`.
pub fn unpack_kept(data_dir: &Path, tree: &Path, version: &str) -> R<PathBuf> {
    unpack_kept_with(data_dir, tree, version, RELEASE_KEYS)
}

fn unpack_kept_with(data_dir: &Path, tree: &Path, version: &str, keys: &[&str]) -> R<PathBuf> {
    let _lock = update_lock(data_dir)?;
    let up = updates_dir(data_dir);
    let name = tree
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let (Ok(v), Ok(n)) = (safe_version(version), safe_version(name)) else {
        return Err(UNVERIFIED.into());
    };
    let expected = up.join(v).join(n);
    let real = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    if tree != expected
        || ![up.as_path(), &up.join(v), &expected]
            .iter()
            .all(|p| real(p))
    {
        return Err(UNVERIFIED.into());
    }
    unpack_verified(tree, keys, "install", |r, _| r.version == version).map(|(_, into)| into)
}

/// The first line of a pending file a verifying build wrote: [`apply_pending`] drops one without it.
pub const STAGED: &str = "nova-staged-verified-v1";

/// `pending.txt`: [`STAGED`], the release's version, the listed key that verified it, the folder.
fn mark_pending(data_dir: &Path, unpacked: &Path, version: &str, key: &str) -> R<PathBuf> {
    let _lock = update_lock(data_dir)?;
    seam("marking");
    kept(unpacked)?;
    let f = pending_file(data_dir);
    let old = std::fs::read_to_string(&f)
        .ok()
        .and_then(|t| staged_folder(data_dir, &t));
    // The new marker replaces the old one in one rename; only then does the old tree go.
    write_whole(&f, &marker(version, key, unpacked)).map_err(crate::e)?;
    seam("mark");
    if let Some(old) = old.filter(|o| o != unpacked) {
        discard(&old);
    }
    Ok(f)
}

fn marker(version: &str, key: &str, folder: &Path) -> String {
    format!("{STAGED}\n{version}\n{key}\n{}\n", folder.display())
}

/// What a withdrawal may remove for the marker's `text`: only when a verifying build wrote it, and only
/// `updates/<its version>/<one plain name>`, each a real folder, no link. Never another path the text names.
fn staged_folder(data_dir: &Path, text: &str) -> Option<PathBuf> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let (version, named) = (*lines.get(1)?, PathBuf::from(lines.get(3)?));
    let name = named.file_name()?.to_str()?;
    let up = updates_dir(data_dir);
    let tree = up
        .join(safe_version(version).ok()?)
        .join(safe_version(name).ok()?);
    let real = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    let contained = [up.as_path(), tree.parent()?, tree.as_path()]
        .iter()
        .all(|p| real(p));
    (lines.first() == Some(&STAGED) && named == tree && contained).then_some(tree)
}

/// What a start says when the staged update does not verify: it is dropped and the running version starts.
pub const UNVERIFIED: &str = "The downloaded update did not verify, so it was not installed.";

/// [`unmark`] could not withdraw the staged update.
pub const UNWITHDRAWN: &str =
    "Nova could not withdraw the update it had staged. It may still go in at the next start.";

/// Withdraws what is staged: the marker first, so nothing ever names a half-removed tree, then the tree
/// [`staged_folder`] allows. [`UNWITHDRAWN`] when the marker cannot be removed: its tree then stays whole.
fn unmark(data_dir: &Path) -> R<()> {
    let _lock = update_lock(data_dir)?;
    unmark_held(data_dir)
}

/// [`unmark`] with [`update_lock`] already held.
fn unmark_held(data_dir: &Path) -> R<()> {
    let f = pending_file(data_dir);
    let text = std::fs::read_to_string(&f).unwrap_or_default();
    match std::fs::remove_file(&f) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(UNWITHDRAWN.into()),
    }
    seam("unmark");
    if let Some(t) = staged_folder(data_dir, &text) {
        discard(&t);
    }
    Ok(())
}

/// The sentence for an update folder a restore left as a link.
pub const LINKED: &str = "The update folder is a link; Nova does not write through it.";

/// A stage, withdrawal or start that waited for another copy of Nova to let go of the update, and gave up.
pub const BUSY: &str = "Another copy of Nova is busy with the update; nothing was changed.";

/// `Ok` for a real folder; [`LINKED`] for a link, or anything else.
fn real(p: &Path) -> R<()> {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => Ok(()),
        _ => Err(LINKED.into()),
    }
}

/// How long a stage, a withdrawal or a start waits for another copy of Nova to let go of the update.
const LOCK_WAIT: Duration = Duration::from_secs(20);

/// `updates/.lock`, held: a stage, a withdrawal and a start each run whole under it, in every process of the app.
/// [`BUSY`] after [`LOCK_WAIT`]; [`LINKED`] when the folder or the lock file is a link.
fn update_lock(data_dir: &Path) -> R<std::fs::File> {
    let up = updates_dir(data_dir);
    std::fs::create_dir_all(&up).map_err(crate::e)?;
    real(&up)?;
    let at = up.join(".lock");
    if std::fs::symlink_metadata(&at).is_ok_and(|m| !m.is_file()) {
        return Err(LINKED.into());
    }
    let f = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&at)
        .map_err(crate::e)?;
    #[cfg(test)]
    let wait = tests::lock_wait().unwrap_or(LOCK_WAIT);
    #[cfg(not(test))]
    let wait = LOCK_WAIT;
    let until = std::time::Instant::now() + wait;
    loop {
        match f.try_lock() {
            Ok(()) => return Ok(f),
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(std::fs::TryLockError::WouldBlock) => return Err(BUSY.into()),
            Err(std::fs::TryLockError::Error(e)) => return Err(crate::e(e)),
        }
    }
}

/// What tells one install of a target from another: a swap under a waiting start changes it. Its identity when that
/// can be read (a read that fails on one side only reads as a change); when it cannot, its modified time as well,
/// which a rename keeps and NTFS does not hand down like the creation time. Never "changed" for every unread
/// identity: a start that is told so hands over to the installed app, and that app would hand over to itself.
type Stamp = (
    Option<u64>,
    u64,
    Option<std::time::SystemTime>,
    Option<std::time::SystemTime>,
);
fn stamp(target: &Path) -> Option<Stamp> {
    let m = std::fs::symlink_metadata(target).ok()?;
    let id = identity(target);
    let modified = if id.is_none() {
        m.modified().ok()
    } else {
        None
    };
    Some((id, m.len(), m.created().ok(), modified))
}

/// The tree a withdrawal of the current marker would remove.
fn marked_tree(data_dir: &Path) -> Option<PathBuf> {
    staged_folder(
        data_dir,
        &std::fs::read_to_string(pending_file(data_dir)).ok()?,
    )
}

/// The folder a start puts in place from the marker's text: only what a verifying build staged, with a key in `keys`
/// and a version above `current`.
fn accepted(text: &str, keys: &[&str], current: &str) -> Option<PathBuf> {
    let mut lines = text.lines();
    let mut next = || lines.next().unwrap_or_default().trim();
    let (marker, version, key, staged) = (next(), next(), next(), PathBuf::from(next()));
    (marker == STAGED
        && keys.contains(&key)
        && cmp_versions(version, current) == std::cmp::Ordering::Greater)
        .then_some(staged)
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

/// Where a test stops the process: before each step of a swap that touches the disk.
fn swap_step() {
    #[cfg(test)]
    tests::swap_step();
}

/// `<path>.<ext>`.
fn beside(p: &Path, ext: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".");
    s.push(ext);
    PathBuf::from(s)
}

/// Writes `text` to `f` whole: a new file beside it, synced, then one rename, and the folder synced, so a power cut
/// leaves the old text or the new.
fn write_whole(f: &Path, text: &str) -> std::io::Result<()> {
    let tmp = beside(f, "new");
    let _ = std::fs::remove_file(&tmp);
    new_file(&tmp)
        .and_then(|mut w| w.write_all(text.as_bytes()).and_then(|_| w.sync_all()))
        .and_then(|_| std::fs::rename(&tmp, f))?;
    #[cfg(unix)]
    if let Some(dir) = f.parent() {
        std::fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// The inode of `target` itself (a folder keeps it through a rename and an exchange), so a start can tell a bundle
/// that was swapped from one that was not, whatever is inside it; on Windows its file index. Without it a swap to an
/// exe of the same length went unseen there, since NTFS gives a file put in place of another the old one's creation
/// time. `None` where there is none to read.
fn identity(target: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::symlink_metadata(target).ok().map(|m| m.ino())
    }
    #[cfg(windows)]
    {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        };
        // Only its attributes, of the entry itself (a folder too, a link not followed), so a running exe is not held.
        let f = std::fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES.0)
            .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
            .open(target)
            .ok()?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the handle is open for the call and `info` is a valid out parameter of the size it writes.
        unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut info) }.ok()?;
        Some(((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = target;
        None
    }
}

/// Swaps two paths in one step: a Mac's `renamex_np` with `RENAME_SWAP` (one volume, APFS or HFS+).
fn exchange(a: &Path, b: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    if tests::no_exchange() {
        return Err(std::io::ErrorKind::Unsupported.into());
    }
    exchange_os(a, b)
}

#[cfg(target_os = "macos")]
fn exchange_os(a: &Path, b: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let c =
        |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(std::io::Error::other);
    let (a, b) = (c(a)?, c(b)?);
    // SAFETY: two NUL-terminated paths that outlive the call.
    match unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

#[cfg(not(target_os = "macos"))]
fn exchange_os(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Puts each `(new, target)` in place, what was there kept as `<target>.old`, in two phases. Prepare moves each new
/// one beside its target as `<target>.new` (a copy across volumes happens here, never into the live target); a
/// failure there removes them and leaves the install as it was. Then the journal `<first target>.swap` is written and
/// [`commit`] runs: a start that finds the journal runs it again, so a stop at any step ends with the new install.
/// The journal holds the new bundle's identity, then `note`: the marker this swap belongs to.
fn swap(pairs: &[(PathBuf, PathBuf)], note: &str) -> R<()> {
    for (_, target) in pairs {
        if old_of(target).exists() {
            return Err(format!(
                "{} is still in use; the update waits for the next start.",
                old_of(target).display()
            ));
        }
    }
    let put = |e: std::io::Error| format!("Could not put the update in place: {e}");
    for (new, target) in pairs {
        remove_any(&beside(target, "new"));
        swap_step();
        if let Err(e) = move_path(new, &beside(target, "new")) {
            pairs
                .iter()
                .for_each(|(_, t)| remove_any(&beside(t, "new")));
            return Err(put(e));
        }
    }
    let targets: Vec<PathBuf> = pairs.iter().map(|(_, t)| t.clone()).collect();
    let Some(first) = targets.first() else {
        return Ok(());
    };
    // A bundle's journal names it; without that, no journal is written and the install stays as it was.
    let swapped = identity(&beside(first, "new"));
    if first.is_dir() && swapped.is_none() {
        remove_any(&beside(first, "new"));
        return Err("Could not put the update in place: the new app cannot be told apart.".into());
    }
    swap_step();
    let swapped = swapped.map(|i| i.to_string()).unwrap_or_default();
    write_whole(&beside(first, "swap"), &format!("{swapped}\n{note}")).map_err(put)?;
    commit(&targets)
}

fn exchanged(next: &Path, target: &Path) -> bool {
    swap_step();
    exchange(next, target).is_ok()
}

/// Puts each `<target>.new` in place of `target`, `target` moved to `<target>.old`, from wherever a stopped run left
/// it, then removes the journal. A bundle goes in by [`exchange`]; where that cannot, and for files, by two renames.
fn commit(targets: &[PathBuf]) -> R<()> {
    let Some(journal) = targets.first().map(|t| beside(t, "swap")) else {
        return Ok(());
    };
    // The new bundle's identity; `None` when the journal cannot be read.
    let swapped: Option<u64> = std::fs::read_to_string(&journal)
        .ok()
        .and_then(|t| t.lines().next()?.trim().parse().ok());
    let put = |e: std::io::Error| format!("Could not put the update in place: {e}");
    for t in targets {
        let (next, old) = (beside(t, "new"), old_of(t));
        if !next.exists() {
            continue;
        }
        // A bundle moves in only when `.new` is the one the journal names: after an exchange `.new` holds the old one,
        // and a journal that cannot be read names none.
        let stays = t.is_dir() && identity(&next) != swapped;
        let done = stays || (t.is_dir() && exchanged(&next, t));
        if !done {
            swap_step();
            if t.exists() && !old.exists() {
                std::fs::rename(t, &old).map_err(put)?;
            }
            swap_step();
            std::fs::rename(&next, t).map_err(put)?;
        }
        if next.exists() {
            swap_step();
            std::fs::rename(&next, &old).map_err(put)?;
        }
    }
    swap_step();
    let _ = std::fs::remove_file(&journal);
    Ok(())
}

/// Runs first on every start: removes the `.old` copies a previous update left (the new app has started), then puts a
/// release a verifying build staged in place of the install `exe` runs from. On a Mac that is the whole bundle around `exe`; elsewhere
/// the app's binary (whatever its name) and the `seqd` beside it. Running files are renamed (both systems allow it),
/// never deleted. `current` is the starting app's version.
pub fn apply_pending(data_dir: &Path, exe: &Path, current: &str) -> R<Applied> {
    apply_with(data_dir, exe, current, RELEASE_KEYS)
}

/// [`apply_pending`] taking only what this build would: a release one of `keys` verified, above `current`. Any other
/// staged update is dropped and the running app stays.
fn apply_with(data_dir: &Path, exe: &Path, current: &str, keys: &[&str]) -> R<Applied> {
    let dir = exe.parent().unwrap_or(Path::new("."));
    let bundle = bundle_of(exe);
    let targets = match &bundle {
        Some(b) => vec![b.clone()],
        None => vec![exe.to_path_buf(), dir.join(exe_name("seqd"))],
    };
    // The whole start holds the lock. Another start that swapped the install meanwhile hands over to the new app;
    // a swap a stop cut short goes on first, even when the lock cannot be had for a reason other than another holder.
    let began = stamp(&targets[0]);
    seam("locking");
    let lock = update_lock(data_dir);
    if lock.as_ref().is_err_and(|e| e == BUSY) {
        return Err(BUSY.into());
    }
    if stamp(&targets[0]) != began {
        return Ok(Applied::Replaced(exe.to_path_buf()));
    }
    let journal = beside(&targets[0], "swap");
    if journal.exists() {
        let swapped = std::fs::read_to_string(&journal).unwrap_or_default();
        let note = swapped.split_once('\n').map(|(_, n)| n.to_string());
        commit(&targets)?;
        if lock.is_ok() && note == std::fs::read_to_string(pending_file(data_dir)).ok() {
            let _ = unmark_held(data_dir);
        }
        return Ok(Applied::Replaced(exe.to_path_buf()));
    }
    let _lock = lock?;
    for t in &targets {
        remove_any(&old_of(t));
        remove_any(&beside(t, "new"));
    }
    let Ok(text) = std::fs::read_to_string(pending_file(data_dir)) else {
        return Ok(Applied::Nothing);
    };
    seam("apply");
    let Some(named) = accepted(&text, keys, current) else {
        let _ = unmark_held(data_dir);
        return Ok(Applied::Nothing);
    };
    // Only `updates/<version>/<name>` as real folders: a tree behind a link is refused aloud.
    let tree = staged_folder(data_dir, &text);
    let linked = [Some(named.as_path()), named.parent()]
        .into_iter()
        .flatten()
        .any(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink()));
    let Some(tree) = tree else {
        let _ = unmark_held(data_dir);
        return if linked {
            Err(LINKED.into())
        } else {
            Ok(Applied::Nothing)
        };
    };
    // The bytes decide, not the marker's text: a stage that does not verify is dropped.
    let mut said = text.lines().skip(1).map(str::trim);
    let (version, key) = (
        said.next().unwrap_or_default(),
        said.next().unwrap_or_default(),
    );
    let found = match unpacked_at_start(&tree, version, key, keys) {
        Ok(found) => found,
        Err(e) => {
            let _ = unmark_held(data_dir);
            return Err(e);
        }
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
            let _ = unmark_held(data_dir);
            return Err("The staged update does not fit this install; it was dropped.".into());
        }
    };
    swap(&pairs, &text)?;
    seam("applied");
    // Only the marker this start put in place.
    if std::fs::read_to_string(pending_file(data_dir)).is_ok_and(|now| now == text) {
        let _ = unmark_held(data_dir);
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
        let data = crate::live::data_dir();
        crate::rt::spawn_blocking(move || check_all(&url, &current, &data))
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

    /// The release [`download`] kept at `path` for `version`, verified again and unpacked afresh; returns that folder,
    /// which the desktop host swaps in once the app has quit.
    pub async fn update_unpack(path: String, version: String) -> R<String> {
        let data = crate::live::data_dir();
        crate::rt::spawn_blocking(move || {
            unpack_kept(&data, Path::new(&path), &version).map(|p| p.to_string_lossy().into_owned())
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

pub mod refused;

#[cfg(test)]
mod model;

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    /// The test-only release key: its seed is this phrase's sha256, as in scripts/release.test.mjs. It signs nothing real.
    const TEST_ONLY_PHRASE: &[u8] = b"nova test-only release key: signs nothing real";
    fn test_key() -> SigningKey {
        SigningKey::from_bytes(&Sha256::digest(TEST_ONLY_PHRASE).into())
    }
    /// Another test-only key, listed nowhere.
    fn other_key() -> SigningKey {
        SigningKey::from_bytes(&Sha256::digest(b"another test-only key").into())
    }
    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }
    fn key_hex(k: &SigningKey) -> String {
        hex(&k.verifying_key().to_bytes())
    }
    /// A signature file as scripts/release.mjs writes it.
    fn sign(k: &SigningKey, manifest: &[u8]) -> String {
        format!(
            "{}\n",
            hex(&k.sign(&[SIGNED_PREFIX, manifest].concat()).to_bytes())
        )
    }
    /// A check with only the test-only key listed.
    fn check(feed: &str, current: &str) -> R<Checked> {
        check_with(feed, current, &[&key_hex(&test_key())], FIRST_SIGNED)
    }
    fn newer(feed: &str, current: &str) -> R<Option<Release>> {
        check(feed, current).map(|c| c.newer)
    }
    /// A start of a build listing only the test-only key, running 0.2.0.
    fn apply(data: &Path, exe: &Path) -> R<Applied> {
        apply_with(data, exe, "0.2.0", &[&key_hex(&test_key())])
    }
    thread_local!(static BETWEEN: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) });
    /// What a test runs inside [`stage`] between its check and its write, or inside a check between its read and its
    /// answer.
    pub(super) fn between() {
        if let Some(f) = BETWEEN.with(|b| b.borrow_mut().take()) {
            f()
        }
    }
    thread_local!(static STOP: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) });
    /// The process stops (a panic the test catches) at the `k`th step of a swap, counting from 0.
    pub(super) fn swap_step() {
        STOP.with(|s| match s.get() {
            Some(0) => {
                s.set(None);
                std::panic::panic_any(Stopped);
            }
            Some(k) => s.set(Some(k - 1)),
            None => {}
        })
    }
    struct Stopped;
    thread_local!(static LOCK_WAIT: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) });
    /// How long [`update_lock`] waits in this test, when it sets one.
    pub(super) fn lock_wait() -> Option<Duration> {
        LOCK_WAIT.with(|w| w.get())
    }
    thread_local!(static NO_EXCHANGE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    /// Whether [`exchange`] answers as a volume that cannot swap.
    pub(super) fn no_exchange() -> bool {
        NO_EXCHANGE.with(|n| n.get())
    }
    /// `apply` with the process stopped at swap step `k`: `None` when it stopped there.
    fn apply_stopped_at(k: usize, data: &Path, exe: &Path) -> Option<R<Applied>> {
        stopped(k, || apply(data, exe))
    }
    /// `f` with the process stopped at swap step `k`: `None` when it stopped there.
    fn stopped<T>(k: usize, f: impl FnOnce() -> T) -> Option<T> {
        STOP.with(|s| s.set(Some(k)));
        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
        STOP.with(|s| s.set(None));
        match got {
            Ok(a) => Some(a),
            Err(p) if p.is::<Stopped>() => None,
            Err(p) => std::panic::resume_unwind(p),
        }
    }
    type Hooks = Vec<(&'static str, Box<dyn FnOnce()>)>;
    thread_local!(static HOOKS: std::cell::RefCell<Hooks> = const { std::cell::RefCell::new(Vec::new()) });
    /// Runs at `seam(at)`: [`between`] at `read` and `stage`, then the first hook a test set for `at`.
    pub(super) fn hook(at: &str) {
        if matches!(at, "read" | "stage") {
            between();
        }
        let f = HOOKS.with(|h| {
            let mut h = h.borrow_mut();
            let i = h.iter().position(|(name, _)| *name == at)?;
            Some(h.remove(i).1)
        });
        if let Some(f) = f {
            f()
        }
    }
    /// The folder the marker names.
    fn marked_folder(data_dir: &Path) -> Option<PathBuf> {
        let text = std::fs::read_to_string(pending_file(data_dir)).ok()?;
        text.lines().nth(3).map(|l| PathBuf::from(l.trim()))
    }
    fn at(name: &'static str, f: impl FnOnce() + 'static) {
        HOOKS.with(|h| h.borrow_mut().push((name, Box::new(f))));
    }
    type Unpacking = Option<Box<dyn FnOnce(&Path)>>;
    thread_local!(static UNPACKING: std::cell::RefCell<Unpacking> = const { std::cell::RefCell::new(None) });
    /// What a test runs as [`fetch`] begins to unpack into a folder.
    pub(super) fn unpacking(into: &Path) {
        if let Some(f) = UNPACKING.with(|u| u.borrow_mut().take()) {
            f(into)
        }
    }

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
    /// A manifest file under `dir` for `version` naming `archive` (with `sum`) for this platform, unsigned.
    fn unsigned(dir: &Path, version: &str, archive: &Path, sum: &str) -> PathBuf {
        let size = std::fs::metadata(archive).map(|m| m.len()).unwrap_or(0);
        let json = serde_json::json!({"version": version, "notes": "Faster start.",
            "platforms": {platform(): {"url": url(archive), "sha256": sum, "size": size},
                          "other-triple": {"url": "file:///none", "sha256": "00", "size": 1}}});
        let f = dir.join(format!("nova-{version}.json"));
        std::fs::write(&f, json.to_string()).unwrap();
        f
    }
    /// [`unsigned`] with `<file>.sig` beside it, by the test-only key.
    fn manifest(dir: &Path, version: &str, archive: &Path, sum: &str) -> PathBuf {
        let f = unsigned(dir, version, archive, sum);
        std::fs::write(sig_of(&f), sign(&test_key(), &std::fs::read(&f).unwrap())).unwrap();
        f
    }
    fn sig_of(f: &Path) -> PathBuf {
        PathBuf::from(format!("{}.sig", f.display()))
    }
    /// A GitHub releases list under `dir`: each entry a tag and its assets (name, file). A `nova.json` with a `.sig`
    /// beside it carries that as its `nova.json.sig` unless the entry names one.
    fn list(dir: &Path, entries: &[(&str, Vec<(&str, PathBuf)>)]) -> String {
        let body: Vec<_> = entries
            .iter()
            .map(|(tag, assets)| {
                let mut assets = assets.clone();
                let sig = assets.iter().find(|(n, _)| *n == MANIFEST).map(|(_, p)| sig_of(p));
                if let Some(sig) = sig.filter(|s| s.exists() && !assets.iter().any(|(n, _)| *n == SIGNATURE)) {
                    assets.push((SIGNATURE, sig));
                }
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
            let r = newer(&feed, current).unwrap().expect("a newer release");
            assert_eq!(
                r.version, "0.2.3",
                "from {current}, the newest release is offered"
            );
        }
        assert!(
            newer(&feed, "0.2.3").unwrap().is_none(),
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
        let c = check(&feed, "0.2.0").unwrap();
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
            newer(&feed, "0.2.1").unwrap().is_none(),
            "the same version is up to date"
        );
        assert!(
            newer(&feed, "0.10.0").unwrap().is_none(),
            "an older release is not an update"
        );
        assert!(
            newer(&url(&d.join("missing.json")), "0.2.0").is_err(),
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
        assert_eq!(check(&feed, "0.2.0").unwrap(), Checked::default());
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
        let r = newer(&feed, "0.2.0").unwrap().unwrap();
        let data = d.join("data");
        let err = download(&r, &data, &mut |_, _| {}).unwrap_err();
        assert!(err.contains("checksum"), "{err}");
        let v = updates_dir(&data).join("9.0.0");
        assert!(!v.join(archive_name(platform())).exists() && !v.join("app").exists());
        assert!(
            !v.exists(),
            "nor a tree, a .part or the version folder of the failed download"
        );
        let mut short = r.clone();
        short.sha256 = sha(&std::fs::read(&a).unwrap());
        short.size = 99;
        assert!(fetch(&short, &Proof::default(), &data, &mut |_, _| {})
            .unwrap_err()
            .contains("bytes"));
        assert_eq!(
            download(&short, &data, &mut |_, _| {}).unwrap_err(),
            REFUSED,
            "a release changed after the check never gets as far as its bytes"
        );
        assert!(
            stage(&data, &v.join("app")).is_err() && !pending_file(&data).exists(),
            "nothing that failed its checksum is staged"
        );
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
        let data = d.join("data");
        let missing = url(&d.join("no-such-feed.json"));
        assert_eq!(
            auto_check(false, &missing, "0.2.0", &data),
            Ok(None),
            "off: the feed is not read at all"
        );
        assert!(
            auto_check(true, &missing, "0.2.0", &data).is_err(),
            "on: the same feed is read (and fails)"
        );
        let a = zip(&d, "a");
        let feed = url(&manifest(
            &d,
            "0.3.0",
            &a,
            &sha(&std::fs::read(&a).unwrap()),
        ));
        assert_eq!(auto_check(false, &feed, "0.2.0", &data), Ok(None));
        assert_eq!(
            auto_check(true, &feed, "0.2.0", &data)
                .unwrap()
                .unwrap()
                .refused,
            Some(REFUSED),
            "on: the feed is read, and Nova's own keys do not know the test-only key"
        );
        assert_eq!(newer(&feed, "0.2.0").unwrap().unwrap().version, "0.3.0");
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
        let r = newer(&feed, "0.2.0").unwrap().unwrap();
        let data = d.join("data");
        let mut seen = Vec::new();
        let unpacked = download(&r, &data, &mut |done, total| seen.push((done, total))).unwrap();
        assert_eq!(seen.last(), Some(&(r.size, r.size)));
        // A download keeps the archive and what verified it; the start unpacks the bundle (1c).
        assert_eq!(kept(&unpacked), Ok(()));

        // Installed somewhere other than ~/Applications.
        let installed = build(&d.join("Somewhere Else"), "old").join(APP_BUNDLE);
        let exe = installed.join("Contents/MacOS/sequence");
        assert_eq!(bundle_of(&exe), Some(installed.clone()));
        assert_eq!(
            apply(&data, &exe).unwrap(),
            Applied::Nothing,
            "nothing staged yet"
        );
        let pending = stage(&data, &unpacked).unwrap();
        assert_eq!(apply(&data, &exe).unwrap(), Applied::Replaced(exe.clone()));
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

        assert_eq!(apply(&data, &exe).unwrap(), Applied::Nothing);
        assert!(
            !old_of(&installed).exists(),
            "the new app's start removes the old one"
        );
    }

    /// A tree under `data` as a download leaves it, for the build "new" in `layout` ("bundle" on a Mac, "files"
    /// anywhere) at `version`: its archive and the manifest naming it, signed by `key`.
    fn signed_tree(
        d: &Path,
        data: &Path,
        layout: &str,
        version: &str,
        key: &SigningKey,
    ) -> PathBuf {
        let a = if cfg!(target_os = "macos") && layout == "files" {
            let (root, a) = (d.join("files-new"), d.join("files-new.zip"));
            std::fs::create_dir_all(&root).unwrap();
            put(&root.join("sequence"), "app new");
            put(&root.join("seqd"), "seqd new");
            let _ = std::fs::remove_file(&a);
            let mut c = std::process::Command::new("ditto");
            c.args(["-c", "-k"]).arg(&root).arg(&a);
            sequence_core::process::hide_console(&mut c);
            assert!(c.status().unwrap().success());
            a
        } else {
            zip(d, "new")
        };
        let m = unsigned(d, version, &a, &sha(&read(&a)));
        let tree = updates_dir(data).join(version).join("t");
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::copy(&a, tree.join(ARCHIVE)).unwrap();
        std::fs::copy(&m, tree.join(MANIFEST)).unwrap();
        put(&tree.join(SIGNATURE), sign(key, &read(&m)));
        tree
    }

    /// An install of `layout` under `d` ("bundle" on a Mac, "files" anywhere) running "old", and "new" staged.
    fn staged_install(d: &Path, layout: &str) -> (PathBuf, PathBuf, PathBuf) {
        let _ = std::fs::remove_dir_all(d);
        std::fs::create_dir_all(d).unwrap();
        let (data, install) = (d.join("data"), d.join("install"));
        let new = signed_tree(d, &data, layout, "9.0.0", &test_key());
        let exe = if layout == "bundle" {
            build(&install, "old")
                .join(APP_BUNDLE)
                .join("Contents/MacOS/sequence")
        } else {
            std::fs::create_dir_all(&install).unwrap();
            put(&install.join(exe_name("seqd")), "seqd old");
            put(&install.join(exe_name("sequence")), "app old");
            install.join(exe_name("sequence"))
        };
        mark_pending(&data, &new, "9.0.0", &key_hex(&test_key())).unwrap();
        (data, exe, new)
    }

    /// The app and its seqd as they are now: both of one build, or what is wrong.
    fn installed(exe: &Path) -> Result<&'static str, String> {
        let seqd = exe.with_file_name(exe_name("seqd"));
        let (app, d) = (std::fs::read_to_string(exe), std::fs::read_to_string(&seqd));
        match (app.as_deref(), d.as_deref()) {
            (Ok("app old"), Ok("seqd old")) => Ok("old"),
            (Ok("app new"), Ok("seqd new")) => Ok("new"),
            other => Err(format!("{other:?}")),
        }
    }

    /// The process stopped before each step of the swap in turn, then started twice. Before the journal the install
    /// is untouched; from the journal on, the next start ends on the new build; the start after leaves nothing over.
    #[test]
    fn a_swap_stopped_at_any_step_leaves_an_app_that_starts() {
        // A bundle swaps in one step where the volume can, else by two renames, as files always do.
        let cases: &[(&str, bool)] = if cfg!(target_os = "macos") {
            &[("files", false), ("bundle", false), ("bundle", true)]
        } else {
            &[("files", false)]
        };
        for &(layout, no_exchange) in cases {
            NO_EXCHANGE.with(|n| n.set(no_exchange));
            let d = tmp(&format!("stop-{layout}-{no_exchange}"));
            let (mut before, mut after) = (0, 0);
            for k in 0.. {
                let (data, exe, staged) = staged_install(&d, layout);
                let targets = match bundle_of(&exe) {
                    Some(b) => vec![b],
                    None => vec![exe.clone(), exe.with_file_name(exe_name("seqd"))],
                };
                let at = format!("{layout} {no_exchange}, stopped at step {k}");
                let Some(_) = apply_stopped_at(k, &data, &exe).map(|a| a.unwrap()) else {
                    let journaled = beside(&targets[0], "swap").exists();
                    // The start unpacks its own copy, so a stop before the journal no longer cuts into the stage (1c).
                    let whole = kept(&staged).is_ok();
                    if !journaled {
                        before += 1;
                        assert_eq!(installed(&exe), Ok("old"), "{at}: untouched");
                    }
                    let next = apply(&data, &exe);
                    let want = if journaled || whole {
                        (Applied::Replaced(exe.clone()), "new")
                    } else {
                        // The stop cut into the stage: it is dropped.
                        (Applied::Nothing, "old")
                    };
                    after += usize::from(journaled);
                    assert_eq!((next, installed(&exe)), (Ok(want.0), Ok(want.1)), "{at}");
                    // The start the new app hands over to.
                    assert_eq!(apply(&data, &exe), Ok(Applied::Nothing), "{at}");
                    assert!(installed(&exe).is_ok(), "{at}: {:?}", installed(&exe));
                    for t in &targets {
                        for left in [old_of(t), beside(t, "new"), beside(t, "swap")] {
                            assert!(!left.exists(), "{at}: {} is left", left.display());
                        }
                    }
                    continue;
                };
                assert_eq!(
                    installed(&exe),
                    Ok("new"),
                    "{layout}: a swap that was not stopped"
                );
                assert!(
                    before > 0 && after > 0,
                    "{layout}: stops before the journal ({before}) and after it ({after})"
                );
                break;
            }
        }
        NO_EXCHANGE.with(|n| n.set(false));
    }

    /// A bundle swap stopped after its exchange: the next start keeps the new bundle in place, whatever its binary
    /// is called and whatever the journal holds.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_bundle_swap_stopped_after_its_exchange_never_goes_back() {
        for case in [
            "another binary name",
            "a journal that cannot be read",
            "a journal naming another folder",
        ] {
            let d = tmp(&format!("back-{}", case.len()));
            let _ = std::fs::remove_dir_all(&d);
            let bundle = |dir: &Path, tag: &str| {
                let b = dir.join(APP_BUNDLE);
                std::fs::create_dir_all(b.join("Contents/MacOS")).unwrap();
                put(&b.join("Contents/MacOS/Nova"), tag);
                b
            };
            let (new, target) = (
                bundle(&d.join("staged"), "new"),
                bundle(&d.join("install"), "old"),
            );
            let bin = |p: &Path| std::fs::read_to_string(p.join("Contents/MacOS/Nova")).ok();
            // Steps: prepare, journal, exchange; stopped before the old bundle goes to `.old`.
            assert!(stopped(3, || swap(&[(new.clone(), target.clone())], "")).is_none());
            assert_eq!(
                bin(&target).as_deref(),
                Some("new"),
                "{case}: stopped after the exchange"
            );
            match case {
                "a journal that cannot be read" => put(&beside(&target, "swap"), "not an identity"),
                "a journal naming another folder" => put(&beside(&target, "swap"), "1"),
                _ => {}
            }
            assert_eq!(commit(std::slice::from_ref(&target)), Ok(()), "{case}");
            assert_eq!(bin(&target).as_deref(), Some("new"), "{case}");
            assert_eq!(bin(&old_of(&target)).as_deref(), Some("old"), "{case}");
            assert!(!beside(&target, "swap").exists(), "{case}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_exchanges_two_folders_in_one_step() {
        let d = tmp("exchange");
        let (a, b) = (d.join("a"), d.join("b"));
        for (dir, name) in [(&a, "x"), (&b, "y")] {
            std::fs::create_dir_all(dir).unwrap();
            put(&dir.join(name), name);
        }
        exchange(&a, &b).unwrap();
        assert!(a.join("y").exists() && b.join("x").exists());
    }

    /// Whether another process could take the update lock now.
    fn lock_free(data: &Path) -> bool {
        std::fs::create_dir_all(updates_dir(data)).unwrap();
        let f = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(updates_dir(data).join(".lock"))
            .unwrap();
        f.try_lock().is_ok()
    }

    /// The desktop host installs from what [`download`] kept (the archive, its manifest and signature, nothing
    /// unpacked), verified again from those bytes and unpacked afresh; anything else is refused.
    #[test]
    fn the_host_installs_only_a_kept_tree_verified_again_and_unpacked_afresh() {
        let (good, _, _) = signed_feed("host", "9.0.0");
        let data = good.parent().unwrap().join("data");
        let r = newer(&url(&good), "0.2.0").unwrap().unwrap();
        let p = download(&r, &data, &mut |_, _| {}).unwrap();
        let mut kept: Vec<String> = std::fs::read_dir(&p)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        kept.sort();
        assert_eq!(
            kept,
            [MANIFEST, SIGNATURE, ARCHIVE].map(String::from).to_vec()
        );
        let listed = key_hex(&test_key());
        let keys = [listed.as_str()];
        let into = unpack_kept_with(&data, &p, "9.0.0", &keys).unwrap();
        assert_eq!(into, p.join("install"));
        assert!(
            payload(&into).is_ok(),
            "a whole app, unpacked from the archive"
        );
        assert_eq!(
            unpack_kept_with(&data, &p, "9.0.0", &keys).unwrap(),
            into,
            "again: the folder is made afresh"
        );
        let other = key_hex(&other_key());
        for (tree, version, keys) in [
            (&p, "9.0.1", &keys[..]),
            (&p, "9.0.0", &[other.as_str()][..]),
            (&good.parent().unwrap().to_path_buf(), "9.0.0", &keys[..]),
        ] {
            assert_eq!(
                unpack_kept_with(&data, tree, version, keys).unwrap_err(),
                UNVERIFIED,
                "{} {version}",
                tree.display()
            );
        }
        put(&p.join(ARCHIVE), b"changed after the download");
        assert_eq!(
            unpack_kept_with(&data, &p, "9.0.0", &keys).unwrap_err(),
            UNVERIFIED,
            "the archive's bytes are checked again"
        );
        assert!(
            !p.join("install").exists(),
            "and nothing unverified is left unpacked"
        );
    }

    #[test]
    fn the_update_lock_is_held_across_a_stage_a_withdrawal_and_a_start() {
        let (good, _, _) = signed_feed("lock", "9.0.0");
        let data = good.parent().unwrap().join("data");
        let r = newer(&url(&good), "0.2.0").unwrap().unwrap();
        let p = download(&r, &data, &mut |_, _| {}).unwrap();
        assert!(lock_free(&data), "the control: free between them");
        let held = std::rc::Rc::new(std::cell::Cell::new(Vec::new()));
        let start = good.parent().unwrap().join("start").join("data");
        for (at_, dd) in [("mark", &data), ("unmark", &data), ("apply", &start)] {
            let (dd, h) = (dd.clone(), held.clone());
            at(at_, move || {
                let mut v = h.take();
                v.push((at_, !lock_free(&dd)));
                h.set(v);
            });
        }
        stage(&data, &p).unwrap();
        unmark(&data).unwrap();
        let d = good.parent().unwrap().join("start");
        let (sdata, exe, _) = staged_install(&d, "files");
        apply(&sdata, &exe).unwrap();
        assert_eq!(
            held.take(),
            vec![("mark", true), ("unmark", true), ("apply", true)]
        );
        assert!(lock_free(&data) && lock_free(&sdata), "and free after");
    }

    /// Two starts at once: the second waited for the lock while the first swapped the install under it. It hands over
    /// to the installed app and removes nothing, never booting its old image beside the new seqd.
    #[test]
    fn a_start_whose_install_changed_while_it_waited_hands_over_and_removes_nothing() {
        let d = tmp("waited");
        let (data, exe, _) = staged_install(&d, "files");
        let first = std::rc::Rc::new(std::cell::RefCell::new(None));
        let (dd, ee, f) = (data.clone(), exe.clone(), first.clone());
        at("locking", move || *f.borrow_mut() = Some(apply(&dd, &ee)));
        let second = apply(&data, &exe);
        assert_eq!(
            first.take(),
            Some(Ok(Applied::Replaced(exe.clone()))),
            "the first start swapped"
        );
        assert_eq!(
            second,
            Ok(Applied::Replaced(exe.clone())),
            "the second hands over"
        );
        let old = std::fs::read_to_string(old_of(&exe)).ok();
        assert_eq!(
            (installed(&exe), old.as_deref()),
            (Ok("new"), Some("app old"))
        );
    }

    /// A start puts in place only the tree `updates/<version>/<name>` holds as real folders: a linked version folder
    /// is refused aloud, and nothing behind it moves.
    #[cfg(unix)]
    #[test]
    fn a_start_never_takes_a_tree_through_a_linked_version_folder() {
        let d = tmp("linked-start");
        let (data, exe, _) = staged_install(&d, "files");
        let tree = d.join("outside").join("1");
        std::fs::create_dir_all(&tree).unwrap();
        put(&tree.join(exe_name("sequence")), "app new");
        put(&tree.join(exe_name("seqd")), "seqd new");
        let version = updates_dir(&data).join("9.0.5");
        std::os::unix::fs::symlink(d.join("outside"), &version).unwrap();
        put(
            &pending_file(&data),
            marker("9.0.5", &key_hex(&test_key()), &version.join("1")),
        );
        assert_eq!(apply(&data, &exe), Err(LINKED.to_string()));
        let kept = tree.join(exe_name("sequence")).exists();
        assert_eq!((kept, installed(&exe)), (true, Ok("old")));
    }

    /// A start that finishes a swap a stop cut short removes the marker only when it is the one that swap put in place.
    #[test]
    fn a_start_that_rolls_a_swap_forward_keeps_a_marker_staged_since() {
        let d = tmp("roll-later");
        let (data, exe, _) = staged_install(&d, "files");
        // Steps: two moves beside the targets, the journal, then the first rename: stopped there.
        assert!(apply_stopped_at(3, &data, &exe).is_none());
        assert!(beside(&exe, "swap").exists(), "a journal left");
        let later = updates_dir(&data).join("9.1.0").join("2");
        std::fs::create_dir_all(&later).unwrap();
        // What a stage keeps (1c): an archive and its proof.
        for f in [ARCHIVE, MANIFEST, SIGNATURE] {
            put(&later.join(f), "later");
        }
        mark_pending(&data, &later, "9.1.0", &key_hex(&test_key())).unwrap();
        let text = std::fs::read_to_string(pending_file(&data)).ok();
        assert_eq!(apply(&data, &exe), Ok(Applied::Replaced(exe.clone())));
        let now = std::fs::read_to_string(pending_file(&data)).ok();
        assert_eq!(
            (installed(&exe), now, later.exists()),
            (Ok("new"), text, true)
        );
    }

    /// A stage checks its tree is whole under the lock, so a start cannot take the tree between the check and the marker.
    #[test]
    fn a_stage_checks_its_tree_under_the_lock() {
        let d = tmp("mark-under-lock");
        let (data, tree) = (d.join("data"), build(&d, "t"));
        let t = tree.clone();
        at("marking", move || std::fs::remove_dir_all(&t).unwrap());
        let got = mark_pending(&data, &tree, "9.0.0", &key_hex(&test_key()));
        assert_eq!(
            (got, pending_file(&data).exists()),
            (Err(MISSING.to_string()), false)
        );
    }

    /// A start waits for a lock another holds only so long, then goes on as it is, the stage kept for the next start.
    #[test]
    fn a_start_waits_for_a_held_lock_only_so_long_then_goes_on_as_it_is() {
        let d = tmp("held");
        let (data, exe, _) = staged_install(&d, "files");
        let (locked, done) = (std::sync::mpsc::channel(), std::sync::mpsc::channel::<()>());
        let path = updates_dir(&data).join(".lock");
        let holder = std::thread::spawn(move || {
            let f = std::fs::OpenOptions::new().write(true).open(path).unwrap();
            f.lock().unwrap();
            locked.0.send(()).unwrap();
            // Held until the start answered, or two seconds.
            let _ = done.1.recv_timeout(Duration::from_secs(2));
        });
        locked.1.recv().unwrap();
        LOCK_WAIT.with(|w| w.set(Some(Duration::from_millis(100))));
        let got = apply(&data, &exe);
        LOCK_WAIT.with(|w| w.set(None));
        let _ = done.0.send(());
        holder.join().unwrap();
        let kept = pending_file(&data).exists();
        assert_eq!(
            (got, installed(&exe), kept),
            (Err(BUSY.to_string()), Ok("old"), true)
        );
    }

    /// `updates/.lock` left as a link by a restore is refused, and nothing is made behind it.
    #[cfg(unix)]
    #[test]
    fn a_lock_file_that_is_a_link_is_refused() {
        let d = tmp("linked-lock");
        let data = d.join("data");
        std::fs::create_dir_all(updates_dir(&data)).unwrap();
        std::os::unix::fs::symlink(d.join("elsewhere"), updates_dir(&data).join(".lock")).unwrap();
        assert_eq!(unmark(&data), Err(LINKED.to_string()));
        assert!(!d.join("elsewhere").exists(), "nothing behind the link");
    }

    #[test]
    fn a_start_removes_only_the_marker_it_put_in_place() {
        let d = tmp("later-marker");
        let (data, exe, _) = staged_install(&d, "files");
        let dd = data.clone();
        at("applied", move || {
            put(
                &pending_file(&dd),
                "a marker staged after this start read its own",
            )
        });
        assert_eq!(apply(&data, &exe), Ok(Applied::Replaced(exe.clone())));
        assert_eq!(
            std::fs::read_to_string(pending_file(&data)).ok().as_deref(),
            Some("a marker staged after this start read its own")
        );
    }

    /// A restore can leave `updates` or a version folder as a link: nothing is written or read through it.
    #[cfg(unix)]
    #[test]
    fn an_update_folder_that_is_a_link_is_never_written_through() {
        let (good, _, _) = signed_feed("linked", "9.0.0");
        let d = good.parent().unwrap();
        let (data, outside) = (d.join("data"), d.join("outside"));
        let r = newer(&url(&good), "0.2.0").unwrap().unwrap();
        let listing = |p: &Path| {
            let mut v: Vec<_> = std::fs::read_dir(p)
                .unwrap()
                .flatten()
                .map(|e| e.file_name())
                .collect();
            v.sort();
            v
        };
        std::fs::create_dir_all(&outside).unwrap();
        put(&outside.join("keep"), "x");
        std::fs::create_dir_all(&data).unwrap();
        std::os::unix::fs::symlink(&outside, updates_dir(&data)).unwrap();
        let before = listing(&outside);
        assert!(download(&r, &data, &mut |_, _| {}).is_err());
        let tree = build(d, "tree");
        assert!(mark_pending(&data, &tree, "9.0.0", &key_hex(&test_key())).is_err());
        assert_eq!(listing(&outside), before, "a linked updates folder");
        put(
            &outside.join("pending.txt"),
            marker("9.0.0", &key_hex(&test_key()), &tree),
        );
        let (_, exe, _) = staged_install(&d.join("start"), "files");
        let before = listing(&outside);
        assert!(apply(&data, &exe).is_err());
        assert_eq!((listing(&outside), installed(&exe)), (before, Ok("old")));
        std::fs::remove_file(updates_dir(&data)).unwrap();
        std::fs::create_dir_all(updates_dir(&data)).unwrap();
        std::os::unix::fs::symlink(&outside, updates_dir(&data).join("9.0.0")).unwrap();
        let before = listing(&outside);
        assert!(download(&r, &data, &mut |_, _| {}).is_err());
        assert_eq!(listing(&outside), before, "a linked version folder");
    }

    /// What goes in is what the start unpacks from the archive it verified, never an app found in the tree.
    #[test]
    fn a_start_puts_in_place_only_what_its_verified_archive_unpacks_to() {
        let d = tmp("planted");
        let (data, exe, tree) = staged_install(&d, "files");
        put(&tree.join(exe_name("sequence")), "app planted");
        assert_eq!(apply(&data, &exe), Ok(Applied::Replaced(exe.clone())));
        assert_eq!(installed(&exe), Ok("new"));
    }

    /// A stage that does not verify with the starting build's own keys is dropped, and the app starts as it is.
    #[test]
    fn a_start_that_cannot_verify_the_stage_drops_it_and_keeps_the_app() {
        let flip = |p: &Path| {
            let mut b = read(p);
            let i = b.len() / 2;
            b[i] ^= 1;
            put(p, b)
        };
        let (k1, k2) = (key_hex(&test_key()), key_hex(&other_key()));
        let resign =
            |t: &Path, k: &SigningKey| put(&t.join(SIGNATURE), sign(k, &read(&t.join(MANIFEST))));
        type Spoil<'a> = &'a dyn Fn(&Path, &Path, &Path);
        let cases: [(&str, &[&str], Spoil); 6] = [
            ("a flipped byte in the archive", &[&k1], &|_, _, t| {
                flip(&t.join(ARCHIVE))
            }),
            ("a flipped byte in the manifest", &[&k1], &|_, _, t| {
                flip(&t.join(MANIFEST))
            }),
            (
                "signed by a key the build does not list",
                &[&k1],
                &|_, _, t| resign(t, &other_key()),
            ),
            (
                "the marker naming another listed key",
                &[&k1, &k2],
                &|_, data, t| put(&pending_file(data), marker("9.0.0", &k2, t)),
            ),
            ("a manifest of another version", &[&k1], &|d, _, t| {
                let m = unsigned(d, "9.0.1", &t.join(ARCHIVE), &sha(&read(&t.join(ARCHIVE))));
                std::fs::copy(m, t.join(MANIFEST)).unwrap();
                resign(t, &test_key());
            }),
            ("no proof, only an app", &[&k1], &|_, _, t| {
                for f in [ARCHIVE, MANIFEST, SIGNATURE] {
                    std::fs::remove_file(t.join(f)).unwrap();
                }
            }),
        ];
        for (i, (case, keys, spoil)) in cases.into_iter().enumerate() {
            let d = tmp(&format!("unverified-{i}"));
            let (data, exe, tree) = staged_install(&d, "files");
            spoil(&d, &data, &tree);
            let got = apply_with(&data, &exe, "0.2.0", keys);
            assert_eq!(
                (
                    got,
                    installed(&exe),
                    pending_file(&data).exists(),
                    tree.exists()
                ),
                (Err(UNVERIFIED.to_string()), Ok("old"), false, false),
                "{case}"
            );
        }
    }

    #[test]
    fn a_windows_update_swaps_the_app_and_seqd_and_keeps_both_old_ones() {
        let d = tmp("files");
        let data = d.join("data");
        let new = signed_tree(&d, &data, "files", "9.0.0", &test_key());
        let install = d.join("Programs").join("SequenceNova");
        std::fs::create_dir_all(&install).unwrap();
        // The running exe keeps whatever name it was installed under.
        let exe = install.join(exe_name("sequence"));
        std::fs::write(&exe, "app old").unwrap();
        std::fs::write(install.join(exe_name("seqd")), "seqd old").unwrap();
        mark_pending(&data, &new, "9.0.0", &key_hex(&test_key())).unwrap();
        assert_eq!(apply(&data, &exe).unwrap(), Applied::Replaced(exe.clone()));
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
        assert_eq!(apply(&data, &exe).unwrap(), Applied::Nothing);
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
        assert!(swap(&[(na.clone(), a.clone()), (missing, b.clone())], "").is_err());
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

    /// A signed manifest for this platform naming `archive`, in a folder of its own.
    fn signed_feed(tag: &str, version: &str) -> (PathBuf, PathBuf, String) {
        let d = tmp(tag);
        let a = zip(&d, tag);
        let s = sha(&read(&a));
        (manifest(&d, version, &a, &s), a, s)
    }
    fn read(p: &Path) -> Vec<u8> {
        std::fs::read(p).unwrap()
    }
    fn put(p: &Path, b: impl AsRef<[u8]>) {
        std::fs::write(p, b).unwrap()
    }
    /// Whether `sig` verifies `m` with only `keys` listed.
    fn ok(m: &[u8], sig: &str, keys: &[&SigningKey]) -> bool {
        let keys: Vec<String> = keys.iter().map(|k| key_hex(k)).collect();
        let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        verify_manifest(m, sig.as_bytes(), &keys)
    }
    fn refused(feed: &str) -> bool {
        check(feed, "0.3.0").unwrap().refused == Some(REFUSED)
    }
    fn offered(feed: &str) -> Option<String> {
        newer(feed, "0.3.0").unwrap().map(|r| r.version)
    }
    const M: &[u8] = br#"{"version":"0.3.0","platforms":{}}"#;

    #[test]
    fn the_signature_is_the_releases_own_asset_not_a_url_built_from_the_manifest() {
        let (m, a, s) = signed_feed("asset", "0.3.1");
        let d = m.parent().unwrap();
        put(&d.join("asset.sig"), sign(&other_key(), &read(&m)));
        assert!(
            sig_of(&m).exists(),
            "a valid signature waits at <manifest url>.sig"
        );
        let feed = |m, sig| list(d, &[("v0.3.1", vec![(MANIFEST, m), (SIGNATURE, sig)])]);
        assert!(
            refused(&feed(m.clone(), d.join("asset.sig"))),
            "the release's own asset"
        );
        let m2 = manifest(d, "0.3.2", &a, &s);
        std::fs::rename(sig_of(&m2), d.join("elsewhere.sig")).unwrap();
        assert_eq!(
            offered(&feed(m2, d.join("elsewhere.sig"))),
            Some("0.3.2".into())
        );
    }

    #[test]
    fn the_manifest_is_verified_as_the_bytes_fetched_before_it_is_read() {
        let d = tmp("bytes");
        let json = serde_json::json!({"version": "0.3.1",
            "platforms": {platform(): {"url": "file:///none", "sha256": "00", "size": 1}}});
        let pretty = serde_json::to_vec_pretty(&json).unwrap();
        let serve = |name: &str, bytes: &[u8], sig: &str| {
            put(&d.join(name), bytes);
            put(&sig_of(&d.join(name)), sig);
            url(&d.join(name))
        };
        let sig = sign(&test_key(), &pretty);
        assert_eq!(
            offered(&serve("signed.json", &pretty, &sig)),
            Some("0.3.1".into())
        );
        let compact = serde_json::to_vec(&json).unwrap();
        assert!(
            refused(&serve("compact.json", &compact, &sig)),
            "the same JSON, other bytes"
        );
        let one = String::from_utf8(pretty).unwrap().replace("0.3.1", "0.3.2");
        assert!(
            refused(&serve("one.json", one.as_bytes(), &sig)),
            "one byte"
        );
        serve("junk.json", b"not json", &sign(&other_key(), b"not json"));
        let feed = list(&d, &[("v0.3.2", vec![(MANIFEST, d.join("junk.json"))])]);
        assert!(
            refused(&feed),
            "refused before it is read, not skipped as unreadable"
        );
    }

    #[test]
    fn what_is_signed_is_the_prefix_line_then_the_manifest() {
        assert_eq!(SIGNED_PREFIX, b"nova-release-manifest-v1\n");
        let bare = hex(&test_key().sign(M).to_bytes());
        assert!(
            !ok(M, &bare, &[&test_key()]),
            "the listed key over the bare bytes"
        );
        assert!(ok(M, &sign(&test_key(), M), &[&test_key()]));
    }

    #[test]
    fn an_empty_key_list_verifies_nothing() {
        assert!(!ok(M, &sign(&test_key(), M), &[]));
        assert!(
            ok(M, &sign(&test_key(), M), &[&test_key()]),
            "with its key listed"
        );
        let (f, _, _) = signed_feed("empty", "0.3.1");
        let c = check_with(&url(&f), "0.3.0", &[], FIRST_SIGNED).unwrap();
        assert_eq!((c.refused, c.newer), (Some(REFUSED), None));
    }

    #[test]
    fn every_release_key_is_a_valid_key() {
        for k in RELEASE_KEYS {
            assert!(
                release_key(k).is_some(),
                "{k} is not a valid ed25519 public key"
            );
        }
        let mut off = [1u8; 32];
        let found = (0..=255).any(|b| {
            off[0] = b;
            VerifyingKey::from_bytes(&off).is_err()
        });
        assert!(found, "some y is not on the curve");
        let good = key_hex(&test_key());
        for bad in [
            "00".repeat(32),
            hex(&off),
            "ab".into(),
            format!("+{}", &good[1..]),
        ] {
            assert!(release_key(&bad).is_none(), "{bad}");
        }
        assert!(release_key(&good).is_some());
    }

    #[test]
    fn the_production_key_list_is_not_empty() {
        assert!(
            !RELEASE_KEYS.is_empty(),
            "Nova's release key is not in RELEASE_KEYS yet (docs/SIGNING.md): this build refuses every update"
        );
    }

    #[test]
    fn rotation_verifies_by_either_listed_key_and_not_by_a_dropped_one() {
        let (old, new) = (test_key(), other_key());
        let dropped = SigningKey::from_bytes(&Sha256::digest(b"a retired test-only key").into());
        assert!(ok(M, &sign(&old, M), &[&old, &new]) && ok(M, &sign(&new, M), &[&old, &new]));
        assert!(!ok(M, &sign(&dropped, M), &[&old, &new]));
        assert!(!ok(M, &sign(&old, M), &[&new]), "old is listed no more");
    }

    #[test]
    fn the_version_comes_from_the_signed_manifest_never_the_tag() {
        let (m, _, _) = signed_feed("tagged", "0.3.1");
        for tag in ["v0.3.5", "v0.1.0"] {
            let feed = list(m.parent().unwrap(), &[(tag, vec![(MANIFEST, m.clone())])]);
            assert_eq!(offered(&feed), Some("0.3.1".into()), "tagged {tag}");
        }
    }

    #[test]
    fn a_release_the_verifier_did_not_produce_is_never_downloaded_or_staged() {
        let d = tmp("unverified");
        let a = zip(&d, "u");
        let m = unsigned(&d, "9.2.0", &a, &sha(&read(&a)));
        let r = parse_manifest(std::str::from_utf8(&read(&m)).unwrap(), platform()).unwrap();
        let (r, data, mut moved) = (r.unwrap(), d.join("data"), false);
        assert_eq!(
            download(&r, &data, &mut |_, _| moved = true),
            Err(REFUSED.into())
        );
        assert!(!moved && !updates_dir(&data).exists(), "not a byte moved");
        assert_eq!(stage(&data, &build(&d, "handmade")), Err(MISSING.into()));
        put(&sig_of(&m), sign(&test_key(), &read(&m)));
        assert_eq!(
            newer(&url(&m), "0.2.0"),
            Ok(Some(r.clone())),
            "the same release, verified"
        );
        let p = download(&r, &data, &mut |_, _| {}).unwrap();
        refused::keep(&data, BUSY);
        assert!(stage(&data, &p).is_ok() && pending_file(&data).exists());
        assert_eq!(
            refused::kept(&data),
            None,
            "a new stage supersedes a start's refusal"
        );
    }

    #[test]
    fn a_refusal_does_not_depend_on_the_feeds_order() {
        let (good, a, s) = signed_feed("order", "0.3.1");
        let d = good.parent().unwrap();
        let g = ("v0.3.1", vec![(MANIFEST, good.clone())]);
        let b = ("v0.3.2", vec![(MANIFEST, unsigned(d, "0.3.2", &a, &s))]);
        let l = ("v0.2.9", vec![(MANIFEST, unsigned(d, "0.2.9", &a, &s))]);
        for order in [
            [g.clone(), b.clone()],
            [b, g.clone()],
            [l.clone(), g.clone()],
            [g, l],
        ] {
            assert!(refused(&list(d, &order)), "{:?}", order.map(|e| e.0));
        }
    }

    #[test]
    fn releases_before_the_first_signed_version_are_dropped_quietly() {
        let (good, a, s) = signed_feed("history", "0.3.0");
        let d = good.parent().unwrap();
        let mut entries = vec![
            ("v0.2.1", vec![(MANIFEST, unsigned(d, "0.2.1", &a, &s))]),
            ("v0.3.0", vec![(MANIFEST, good.clone())]),
            ("v0.2.2", vec![(MANIFEST, unsigned(d, "0.2.2", &a, &s))]),
        ];
        let c = check(&list(d, &entries), "0.2.2").unwrap();
        let versions: Vec<&str> = c.releases.iter().map(|r| r.version.as_str()).collect();
        assert_eq!((c.refused, versions), (None, vec!["0.3.0"]));
        entries.push(("v0.2.3", vec![(MANIFEST, unsigned(d, "0.2.3", &a, &s))]));
        assert!(
            refused(&list(d, &entries)),
            "the first signed version is not history"
        );
    }

    #[test]
    fn refused_wins_over_an_older_verified_release_on_offer() {
        let (good, a, s) = signed_feed("wins", "0.3.0");
        let d = good.parent().unwrap();
        let bad = unsigned(d, "0.3.1", &a, &s);
        put(&sig_of(&bad), sign(&other_key(), &read(&bad)));
        let g = ("v0.3.0", vec![(MANIFEST, good.clone())]);
        let c = check(
            &list(d, &[g.clone(), ("v0.3.1", vec![(MANIFEST, bad)])]),
            "0.2.5",
        );
        let nothing = Checked {
            refused: Some(REFUSED),
            ..Checked::default()
        };
        assert_eq!(
            c,
            Ok(nothing.clone()),
            "the one sentence, nothing on offer, so no alert"
        );
        assert_eq!(
            UpdateState::from_checked("0.2.5", &nothing),
            UpdateState::Refused
        );
        let c = check(&list(d, &[g]), "0.2.5").unwrap();
        let up = UpdateState::from_checked("0.2.5", &c);
        assert!(matches!(up, UpdateState::Available { release, .. } if release.version == "0.3.0"));
    }

    #[test]
    fn a_one_manifest_feed_that_fails_is_refused_not_an_error() {
        let (good, a, s) = signed_feed("one", "0.3.1");
        let d = good.parent().unwrap();
        assert_eq!(
            offered(&url(&good)),
            Some("0.3.1".into()),
            "<feed>.sig beside it"
        );
        assert!(refused(&url(&unsigned(d, "0.3.2", &a, &s))));
        put(&d.join("junk.json"), "not json");
        assert!(refused(&url(&d.join("junk.json"))));
        assert!(
            check(&url(&d.join("none.json")), "0.3.0").is_err(),
            "no feed is no answer"
        );
    }

    #[test]
    fn a_refused_check_withdraws_an_update_already_staged() {
        let (good, a, s) = signed_feed("withdraw", "9.0.0");
        let d = good.parent().unwrap();
        let g = ("v9.0.0", vec![(MANIFEST, good.clone())]);
        let feed = list(d, std::slice::from_ref(&g));
        let (r, data) = (newer(&feed, "0.2.0").unwrap().unwrap(), d.join("data"));
        let p = download(&r, &data, &mut |_, _| {}).unwrap();
        stage(&data, &p).unwrap();
        list(
            d,
            &[
                ("v9.1.0", vec![(MANIFEST, unsigned(d, "9.1.0", &a, &s))]),
                g.clone(),
            ],
        );
        assert!(refused(&feed));
        assert_eq!(
            stage(&data, &p),
            Err(MISSING.into()),
            "Restart now on the staged folder"
        );
        assert_eq!(
            download(&r, &data, &mut |_, _| {}),
            Err(REFUSED.into()),
            "nor again"
        );
        assert!(
            pending_file(&data).exists(),
            "a check alone leaves the file"
        );
        let auto = auto_check(true, &feed, "0.2.0", &data).unwrap().unwrap();
        assert_eq!(
            (auto.refused, pending_file(&data).exists()),
            (Some(REFUSED), false),
            "the automatic check, as the app runs it, withdraws the file"
        );
        let exe = d.join("install").join(exe_name("sequence"));
        assert_eq!(
            apply(&data, &exe),
            Ok(Applied::Nothing),
            "the next start keeps it"
        );
        list(d, &[g]);
        assert_eq!(
            newer(&feed, "0.2.0"),
            Ok(Some(r)),
            "a feed that verifies again offers it"
        );
    }

    #[test]
    fn an_update_an_older_build_staged_is_dropped_not_applied() {
        let d = tmp("old-pending");
        let (new, data, install) = (d.join("app"), d.join("data"), d.join("install"));
        for (dir, v) in [(&new, "new"), (&install, "old")] {
            std::fs::create_dir_all(dir).unwrap();
            put(&dir.join(exe_name("sequence")), format!("app {v}"));
            put(&dir.join(exe_name("seqd")), format!("seqd {v}"));
        }
        let exe = install.join(exe_name("sequence"));
        std::fs::create_dir_all(updates_dir(&data)).unwrap();
        put(&pending_file(&data), format!("{}\n", new.display()));
        let kept = (apply(&data, &exe), pending_file(&data).exists(), read(&exe));
        assert_eq!(
            kept,
            (Ok(Applied::Nothing), false, b"app old".to_vec()),
            "the old one-line form"
        );
        let tree = signed_tree(&d, &data, "files", "9.0.0", &test_key());
        mark_pending(&data, &tree, "9.0.0", &key_hex(&test_key())).unwrap();
        assert_eq!(
            apply(&data, &exe),
            Ok(Applied::Replaced(exe.clone())),
            "what this build stages"
        );
    }

    #[test]
    fn a_start_applies_only_what_the_starting_build_would_accept() {
        let (good, _, _) = signed_feed("start", "9.0.0");
        let (d, (k1, k2)) = (
            good.parent().unwrap(),
            (key_hex(&test_key()), key_hex(&other_key())),
        );
        let (data, root) = (d.join("data"), build(&d.join("install"), "old"));
        let exe = if cfg!(target_os = "macos") {
            root.join(APP_BUNDLE).join("Contents/MacOS/sequence")
        } else {
            root.join(exe_name("sequence"))
        };
        let r = newer(&url(&good), "0.2.0").unwrap().unwrap();
        // A start that drops the staged update removes its folder too, so each start here downloads it again.
        let start = |running: &str, keys: &[&str]| {
            let p = download(&r, &data, &mut |_, _| {}).unwrap();
            stage(&data, &p).unwrap();
            let got = apply_with(&data, &exe, running, keys);
            (got, pending_file(&data).exists(), read(&exe))
        };
        let kept = (Ok(Applied::Nothing), false, b"app old".to_vec());
        assert_eq!(
            start("0.2.0", &[&k2]),
            kept,
            "staged under [K1], started listing only [K2]"
        );
        assert_eq!(start("9.0.0", &[&k1]), kept, "a version at the running one");
        assert_eq!(start("9.0.1", &[&k1]), kept, "a version below it");
        let applied = (
            Ok(Applied::Replaced(exe.clone())),
            false,
            b"app start".to_vec(),
        );
        assert_eq!(start("0.2.0", &[&k1]), applied, "the build that staged it");
    }

    #[test]
    fn a_refusal_and_a_stage_come_one_wholly_after_the_other() {
        let (good, a, s) = signed_feed("race", "9.0.0");
        let d = good.parent().unwrap().to_path_buf();
        let g = ("v9.0.0", vec![(MANIFEST, good.clone())]);
        let (feed, data) = (list(&d, std::slice::from_ref(&g)), d.join("data"));
        let r = newer(&feed, "0.2.0").unwrap().unwrap();
        let p = download(&r, &data, &mut |_, _| {}).unwrap();
        list(
            &d,
            &[
                ("v9.1.0", vec![(MANIFEST, unsigned(&d, "9.1.0", &a, &s))]),
                g,
            ],
        );
        // A refusal lands while the stage is between its check and its write.
        let (slot, f, dd) = (
            std::sync::Arc::new(Mutex::new(None)),
            feed.clone(),
            data.clone(),
        );
        let out = slot.clone();
        BETWEEN.with(|b| {
            *b.borrow_mut() = Some(Box::new(move || {
                let t = std::thread::spawn(move || check_all(&f, "0.2.0", &dd));
                let until = std::time::Instant::now() + Duration::from_secs(1);
                while !t.is_finished() && std::time::Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(10));
                }
                *held(&out) = Some(t);
            }))
        });
        assert!(stage(&data, &p).is_ok(), "its check came first");
        let refusal = held(&slot).take().unwrap().join().unwrap();
        assert_eq!(refusal.unwrap().refused, Some(REFUSED));
        assert!(
            !pending_file(&data).exists(),
            "the refusal withdrew what the stage wrote"
        );
        // The refusal first: the stage after it is refused.
        assert_eq!(stage(&data, &p), Err(MISSING.into()));
        assert!(!pending_file(&data).exists());
    }

    /// update/model.rs: Begin(Two), Begin(Three), Answer(1), Answer(0), Download(1), Unpack, Downloaded, Later(1),
    /// Restart.
    #[test]
    fn a_check_that_read_the_feed_first_never_brings_back_what_a_later_refusal_forgot() {
        let (good, a, s) = signed_feed("stale", "9.0.0");
        let d = good.parent().unwrap().to_path_buf();
        let g = ("v9.0.0", vec![(MANIFEST, good.clone())]);
        let (feed, data) = (list(&d, std::slice::from_ref(&g)), d.join("data"));
        let r = newer(&feed, "0.2.0").unwrap().unwrap();
        let f = feed.clone();
        BETWEEN.with(|b| {
            *b.borrow_mut() = Some(Box::new(move || {
                list(
                    &d,
                    &[
                        ("v9.1.0", vec![(MANIFEST, unsigned(&d, "9.1.0", &a, &s))]),
                        g,
                    ],
                );
                assert!(refused(&f), "a check that reads after it answers before it");
            }))
        });
        let first = check(&feed, "0.2.0").unwrap();
        assert_eq!(
            (first.refused, first.newer),
            (Some(REFUSED), None),
            "it answers what the later read found"
        );
        assert_eq!(download(&r, &data, &mut |_, _| {}), Err(REFUSED.into()));
    }

    /// update/model.rs: Begin(Two), Answer(0), Download(0), Unpack, Downloaded, Download(0), Unpack, Later(0).
    #[test]
    fn the_staged_version_downloaded_again_is_never_put_in_place_half_unpacked() {
        let (good, _, _) = signed_feed("again", "9.0.0");
        let d = good.parent().unwrap();
        let (data, root) = (d.join("data"), build(&d.join("install"), "old"));
        let exe = if cfg!(target_os = "macos") {
            root.join(APP_BUNDLE).join("Contents/MacOS/sequence")
        } else {
            root.join(exe_name("sequence"))
        };
        let r = newer(&url(&good), "0.2.0").unwrap().unwrap();
        let p = download(&r, &data, &mut |_, _| {}).unwrap();
        stage(&data, &p).unwrap();
        let (dd, pp, ee) = (data.clone(), p.clone(), exe.clone());
        // The second unpack is cut after the two binaries: Restart now on the first, or the app quits and starts.
        UNPACKING.with(|u| {
            *u.borrow_mut() = Some(Box::new(move |into: &Path| {
                let bin = if cfg!(target_os = "macos") {
                    into.join(APP_BUNDLE).join("Contents").join("MacOS")
                } else {
                    into.to_path_buf()
                };
                std::fs::create_dir_all(&bin).unwrap();
                put(&bin.join(exe_name("sequence")), "app half");
                put(&bin.join(exe_name("seqd")), "seqd half");
                let _ = stage(&dd, &pp);
                let _ = apply(&dd, &ee);
            }))
        });
        let _ = download(&r, &data, &mut |_, _| {});
        assert_eq!(
            read(&exe),
            b"app again".to_vec(),
            "the whole staged app, never the half one"
        );
    }

    /// update/model.rs: Begin(Two), Answer(0), Download(0), Unpack, Downloaded, Later(0), Restart.
    #[test]
    fn an_update_withdrawn_dropped_or_replaced_takes_its_folder_with_it() {
        let (good, a, s) = signed_feed("unmark", "9.0.0");
        let d = good.parent().unwrap();
        let g = ("v9.0.0", vec![(MANIFEST, good.clone())]);
        let h = ("v9.0.1", vec![(MANIFEST, manifest(d, "9.0.1", &a, &s))]);
        let (feed, data) = (list(d, &[g.clone(), h.clone()]), d.join("data"));
        let exe = d.join("install").join(exe_name("sequence"));
        let staged = |version: &str| {
            let c = check(&feed, "0.2.0").unwrap();
            let r = c
                .releases
                .into_iter()
                .find(|r| r.version == version)
                .unwrap();
            let p = download(&r, &data, &mut |_, _| {}).unwrap();
            stage(&data, &p).unwrap();
            p
        };
        let p = staged("9.0.0");
        list(
            d,
            &[
                ("v9.1.0", vec![(MANIFEST, unsigned(d, "9.1.0", &a, &s))]),
                g.clone(),
                h.clone(),
            ],
        );
        assert_eq!(
            check_all(&feed, "0.2.0", &data).map(|c| c.refused),
            Ok(Some(REFUSED))
        );
        assert!(!p.exists(), "a refusal withdraws it");
        list(d, &[g, h]);
        let p = staged("9.0.0");
        assert_eq!(
            apply_with(&data, &exe, "9.0.0", &[&key_hex(&test_key())]),
            Ok(Applied::Nothing)
        );
        assert!(!p.exists(), "a start that would not take it drops it");
        let (p, q) = (staged("9.0.0"), staged("9.0.1"));
        assert_eq!(
            (p.exists(), q.exists()),
            (false, true),
            "another version staged in its place"
        );
    }

    #[test]
    fn a_withdrawal_removes_only_a_version_folder_under_updates_never_a_path_the_marker_names() {
        let d = tmp("unmark-paths");
        let (data, outside) = (d.join("data"), d.join("outside"));
        let up = updates_dir(&data);
        let staged = |line: &Path, header: &str| {
            std::fs::create_dir_all(&up).unwrap();
            let text = format!("{header}\n9.0.0\nk\n{}\n", line.display());
            put(&pending_file(&data), text);
        };
        let kept = |what: &str| {
            for p in [data.join("store.db"), outside.join("x").join("keep")] {
                assert!(p.exists(), "{what}: {} removed", p.display());
            }
        };
        std::fs::create_dir_all(outside.join("x")).unwrap();
        put(&outside.join("x").join("keep"), "x");
        std::fs::create_dir_all(&up).unwrap();
        put(&data.join("store.db"), "the person's store");
        for line in [
            up.join(".."),
            up.join("..").join("x"),
            outside.join("x"),
            up.join("9.0.0").join(".."),
        ] {
            staged(&line, STAGED);
            let _ = unmark(&data);
            kept(&line.display().to_string());
        }
        let folder = up.join("9.0.0").join("1");
        std::fs::create_dir_all(&folder).unwrap();
        staged(&folder, "nova-staged-v0");
        let _ = unmark(&data);
        assert!(
            folder.exists(),
            "a marker this build did not write names nothing it removes"
        );
        #[cfg(unix)]
        {
            std::fs::remove_dir_all(up.join("9.0.0")).unwrap();
            std::os::unix::fs::symlink(&outside, up.join("9.0.0")).unwrap();
            staged(&up.join("9.0.0").join("x"), STAGED);
            let _ = unmark(&data);
            kept("through a link");
            std::fs::remove_file(up.join("9.0.0")).unwrap();
        }
        std::fs::create_dir_all(&folder).unwrap();
        staged(&folder, STAGED);
        let _ = unmark(&data);
        assert!(
            !folder.exists() && !pending_file(&data).exists(),
            "the control: a staged version goes"
        );
        assert!(safe_version("..").is_err() && safe_version(".").is_err());
    }

    /// A download keeps, in its own tree, the manifest bytes and the signature its check verified, and the archive
    /// whose size and sha256 that manifest names: what a start verifies again.
    #[test]
    fn a_download_keeps_the_manifest_the_signature_and_the_archive_its_check_verified() {
        let (m, a, _) = signed_feed("proof", "9.0.0");
        let data = m.parent().unwrap().join("data");
        let r = newer(&url(&m), "0.2.0").unwrap().unwrap();
        let tree = download(&r, &data, &mut |_, _| {}).unwrap();
        for (kept, from) in [(MANIFEST, m.clone()), (SIGNATURE, sig_of(&m)), (ARCHIVE, a)] {
            assert_eq!(
                std::fs::read(tree.join(kept)).ok(),
                Some(read(&from)),
                "{kept}"
            );
        }
        // And nothing else: the copy unpacked to prove the archive is gone, so an update costs about two app sizes.
        let mut held: Vec<_> = std::fs::read_dir(&tree)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        held.sort();
        assert_eq!(
            held,
            [MANIFEST, SIGNATURE, ARCHIVE].map(std::ffi::OsString::from)
        );
    }

    #[test]
    fn two_downloads_of_one_version_at_once_each_publish_their_own_tree_and_one_stays_staged() {
        let (good, _, _) = signed_feed("twice", "9.0.0");
        let data = good.parent().unwrap().join("data");
        let r = newer(&url(&good), "0.2.0").unwrap().unwrap();
        // Both pause after their bytes are checked, until the other gets there too (or two seconds pass).
        let both = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let run = |both: std::sync::Arc<std::sync::atomic::AtomicUsize>| {
            let (r, data) = (r.clone(), data.clone());
            std::thread::spawn(move || {
                UNPACKING.with(|u| {
                    *u.borrow_mut() = Some(Box::new(move |_: &Path| {
                        both.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let until = std::time::Instant::now() + Duration::from_secs(2);
                        while both.load(std::sync::atomic::Ordering::SeqCst) < 2
                            && std::time::Instant::now() < until
                        {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                    }))
                });
                download(&r, &data, &mut |_, _| {})
            })
        };
        let (a, b) = (run(both.clone()), run(both));
        let (p, q) = (a.join().unwrap().unwrap(), b.join().unwrap().unwrap());
        assert_ne!(p, q, "each download publishes its own tree");
        // A whole tree is its archive and proof; the start unpacks the app (1c).
        assert!(kept(&p).is_ok() && kept(&q).is_ok());
        stage(&data, &p).unwrap();
        stage(&data, &q).unwrap();
        assert_eq!(
            (p.exists(), marked_folder(&data)),
            (false, Some(q.clone())),
            "one whole tree stays staged"
        );
    }

    /// The re-download's fix must not clear the folder a live marker names: a resource beside the binaries survives.
    #[test]
    fn a_download_never_touches_the_folder_a_live_marker_names() {
        let (good, _, _) = signed_feed("live", "9.0.0");
        let data = good.parent().unwrap().join("data");
        let r = newer(&url(&good), "0.2.0").unwrap().unwrap();
        let p = download(&r, &data, &mut |_, _| {}).unwrap();
        stage(&data, &p).unwrap();
        put(&p.join("resource"), "a file the binaries need");
        let q = download(&r, &data, &mut |_, _| {}).unwrap();
        assert!(
            p.join("resource").exists(),
            "the staged tree is whole while its marker lives"
        );
        let (dd, pp, qq) = (data.clone(), p.clone(), q.clone());
        at("mark", move || {
            assert_eq!(marked_folder(&dd), Some(qq), "the new marker first");
            assert!(pp.join("resource").exists(), "then the old tree goes");
        });
        stage(&data, &q).unwrap();
        assert!(!p.exists());
        let (dd, qq, ran) = (
            data.clone(),
            q.clone(),
            std::rc::Rc::new(std::cell::Cell::new(false)),
        );
        let seen = ran.clone();
        at("unmark", move || {
            let order = (
                pending_file(&dd).exists(),
                // A whole tree is its archive and proof (1c).
                qq.join("resource").exists() || kept(&qq).is_ok(),
            );
            assert_eq!(
                order,
                (false, true),
                "the marker goes, its tree still whole"
            );
            seen.set(true);
        });
        let _ = unmark(&data);
        assert!(ran.get(), "the seam ran");
        assert!(!q.exists());
    }

    #[test]
    fn a_refusal_withdraws_under_the_lock_so_a_stage_that_says_ok_stays_staged() {
        let (good, _, _) = signed_feed("withdraw-lock", "9.0.0");
        let d = good.parent().unwrap().to_path_buf();
        let feed = list(&d, &[("v9.0.0", vec![(MANIFEST, good.clone())])]);
        let data = d.join("data");
        let r = newer(&feed, "0.2.0").unwrap().unwrap();
        let p = download(&r, &data, &mut |_, _| {}).unwrap();
        stage(&data, &p).unwrap();
        // The withdrawal runs while the refusal's step still holds the lock a stage takes: no stage falls between.
        let held_then = std::rc::Rc::new(std::cell::Cell::new(None));
        let seen = held_then.clone();
        at("withdraw", move || seen.set(Some(CORE.try_lock().is_err())));
        assert!(check_all(&feed, "0.2.0", &data).is_ok_and(|c| c.refused.is_some()));
        assert_eq!(held_then.get(), Some(true), "the seam ran, under the lock");
        assert!(!pending_file(&data).exists() && !p.exists());
        assert_eq!(
            stage(&data, &p),
            Err(MISSING.into()),
            "what it withdrew is not staged again"
        );
    }

    /// Stage tree 1, stage tree 2 in its place, then a Restart now still on screen for tree 1 while a third download
    /// unpacks.
    #[test]
    fn a_replaced_tree_is_never_staged_again_and_its_path_never_names_another_download() {
        let (good, _, _) = signed_feed("retired", "9.0.0");
        let data = good.parent().unwrap().join("data");
        let r = newer(&url(&good), "0.2.0").unwrap().unwrap();
        let first = download(&r, &data, &mut |_, _| {}).unwrap();
        stage(&data, &first).unwrap();
        let second = download(&r, &data, &mut |_, _| {}).unwrap();
        stage(&data, &second).unwrap();
        let (dd, ff) = (data.clone(), first.clone());
        UNPACKING.with(|u| {
            *u.borrow_mut() = Some(Box::new(move |into: &Path| {
                assert_ne!(into, ff.as_path(), "a retired path names no new download");
                let bin = if cfg!(target_os = "macos") {
                    into.join(APP_BUNDLE).join("Contents").join("MacOS")
                } else {
                    into.to_path_buf()
                };
                std::fs::create_dir_all(&bin).unwrap();
                put(&bin.join(exe_name("sequence")), "app half");
                put(&bin.join(exe_name("seqd")), "seqd half");
                assert_eq!(
                    stage(&dd, &ff),
                    Err(MISSING.into()),
                    "the stale Restart now"
                );
                assert_ne!(
                    marked_folder(&dd).as_deref(),
                    Some(into),
                    "no marker names a half tree"
                );
                // Back to the empty folder the unpack expects: unzip (Linux) will not overwrite a file and fails.
                std::fs::remove_dir_all(into).unwrap();
                std::fs::create_dir(into).unwrap();
            }))
        });
        let third = download(&r, &data, &mut |_, _| {}).unwrap();
        assert_eq!(stage(&data, &first), Err(MISSING.into()));
        assert_eq!(marked_folder(&data), Some(second));
        assert_ne!(third, first);
    }

    /// The marker can be neither removed nor emptied: the tree it names stays whole, and the answer says so.
    #[cfg(unix)]
    #[test]
    fn a_withdrawal_that_cannot_remove_the_marker_leaves_its_tree_whole_and_says_so() {
        use std::os::unix::fs::PermissionsExt;
        let (good, _, _) = signed_feed("stuck", "9.0.0");
        let data = good.parent().unwrap().join("data");
        let r = newer(&url(&good), "0.2.0").unwrap().unwrap();
        let p = download(&r, &data, &mut |_, _| {}).unwrap();
        stage(&data, &p).unwrap();
        let files = |p: &Path| {
            let mut out = Vec::new();
            let mut todo = vec![p.to_path_buf()];
            while let Some(d) = todo.pop() {
                for e in std::fs::read_dir(&d).unwrap().flatten() {
                    let path = e.path();
                    if path.is_dir() {
                        todo.push(path)
                    } else {
                        out.push(path)
                    }
                }
            }
            out.sort();
            out
        };
        let before = files(&p);
        let mode = |p: &Path, m: u32| {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap()
        };
        mode(&pending_file(&data), 0o444);
        mode(&updates_dir(&data), 0o555);
        let got = (
            unmark(&data),
            check_all(&url(&good), "0.2.0", &data).map(|c| c.refused),
        );
        mode(&updates_dir(&data), 0o755);
        mode(&pending_file(&data), 0o644);
        assert_eq!(got, (Err(UNWITHDRAWN.into()), Err(UNWITHDRAWN.into())));
        assert!(pending_file(&data).exists());
        assert_eq!(files(&p), before, "every file of the tree is still there");
    }

    /// A marker in the four-line shape the build before this one wrote names `<version>/app`.
    #[test]
    fn a_marker_the_previous_build_wrote_is_applied_or_withdrawn_whole() {
        let (good, _, _) = signed_feed("legacy", "9.0.0");
        let d = good.parent().unwrap();
        let (data, root) = (d.join("data"), build(&d.join("install"), "old"));
        let exe = if cfg!(target_os = "macos") {
            root.join(APP_BUNDLE).join("Contents/MacOS/sequence")
        } else {
            root.join(exe_name("sequence"))
        };
        let r = newer(&url(&good), "0.2.0").unwrap().unwrap();
        let legacy = updates_dir(&data).join("9.0.0").join("app");
        let staged = || {
            let p = download(&r, &data, &mut |_, _| {}).unwrap();
            let _ = std::fs::remove_dir_all(&legacy);
            std::fs::rename(&p, &legacy).unwrap();
            put(
                &pending_file(&data),
                marker("9.0.0", &key_hex(&test_key()), &legacy),
            );
        };
        staged();
        let _ = unmark(&data);
        assert!(
            !legacy.exists() && !pending_file(&data).exists(),
            "a withdrawal takes it"
        );
        staged();
        assert_eq!(
            apply(&data, &exe),
            Ok(Applied::Replaced(exe.clone())),
            "a start puts it in"
        );
        assert_eq!(read(&exe), b"app legacy".to_vec());
    }

    #[test]
    fn a_failing_release_is_history_only_when_tagged_a_whole_version_before_the_first_signed() {
        let (good, a, s) = signed_feed("tags", "0.3.1");
        let d = good.parent().unwrap();
        let g = ("v0.3.1", vec![(MANIFEST, good.clone())]);
        let bad = unsigned(d, "0.3.2", &a, &s);
        for tag in [
            "latest",
            "nightly",
            "vNext",
            "v0.2.3-rc.1",
            "v0.2.2-rc.1",
            "v0.2",
            "V0.2.2",
            "",
            "v0.2.99999999999999999999",
            "v18446744073709551616.0.0",
            "v00.02.02",
        ] {
            assert!(
                refused(&list(d, &[g.clone(), (tag, vec![(MANIFEST, bad.clone())])])),
                "{tag:?}"
            );
        }
        for tag in ["v0.2.2", "0.2.1"] {
            let feed = list(d, &[g.clone(), (tag, vec![(MANIFEST, bad.clone())])]);
            assert_eq!(offered(&feed), Some("0.3.1".into()), "{tag}: history");
        }
    }

    #[test]
    fn a_release_without_a_manifest_is_neither_offered_nor_refused() {
        let (good, _, _) = signed_feed("bare", "0.3.1");
        let d = good.parent().unwrap();
        let (g, bare) = (
            ("v0.3.1", vec![(MANIFEST, good.clone())]),
            ("v0.3.2", vec![("notes.md", good.clone())]),
        );
        for order in [[g.clone(), bare.clone()], [bare, g]] {
            let c = check(&list(d, &order), "0.3.0").unwrap();
            assert_eq!(
                (c.refused, c.newer.map(|r| r.version)),
                (None, Some("0.3.1".into()))
            );
        }
    }

    /// docs/SIGNING.md's rotation, release by release: each build's keys and first signed version against the feed.
    #[test]
    fn a_rotation_as_signing_md_gives_it_ends_with_installs_that_update() {
        let (old, new) = (key_hex(&test_key()), key_hex(&other_key()));
        let d = tmp("rotation");
        let (a, mut feed) = (zip(&d, "rotation"), Vec::new());
        let mut publish = |version: &str, k: &SigningKey| {
            let m = unsigned(&d, version, &a, &sha(&read(&a)));
            put(&sig_of(&m), sign(k, &read(&m)));
            feed.push((format!("v{version}"), m));
            let entries: Vec<_> = feed
                .iter()
                .map(|(t, m)| (t.as_str(), vec![(MANIFEST, m.clone())]))
                .collect();
            list(&d, &entries)
        };
        let ask = |feed: &str, running: &str, keys: &[&str], first: &str| {
            let c = check_with(feed, running, keys, first).unwrap();
            (c.refused.is_some(), c.newer.map(|r| r.version))
        };
        let (was, both, after) = ([old.as_str()], [old.as_str(), new.as_str()], [new.as_str()]);
        publish("0.3.0", &test_key());
        // 1. The new key listed beside the old one, the release signed by the old key.
        let url = publish("0.4.0", &test_key());
        assert_eq!(
            ask(&url, "0.3.0", &was, "0.2.3"),
            (false, Some("0.4.0".into())),
            "the old install takes it"
        );
        assert_eq!(ask(&url, "0.4.0", &both, "0.2.3"), (false, None));
        // 2. The old key dropped, FIRST_SIGNED moved to this release, signed by the new key.
        let url = publish("0.5.0", &other_key());
        assert_eq!(
            ask(&url, "0.4.0", &both, "0.2.3"),
            (false, Some("0.5.0".into()))
        );
        assert_eq!(
            ask(&url, "0.5.0", &after, "0.5.0"),
            (false, None),
            "what the old key signed is history"
        );
        assert_eq!(
            ask(&url, "0.3.0", &was, "0.2.3"),
            (true, None),
            "both out, as after a leak: an install that has neither is refused and offered nothing"
        );
        // After: the new key signs what follows, and the dropped key signs nothing 0.5.0 takes.
        let url = publish("0.6.0", &other_key());
        assert_eq!(
            ask(&url, "0.5.0", &after, "0.5.0"),
            (false, Some("0.6.0".into()))
        );
        let url = publish("0.6.1", &test_key());
        assert_eq!(
            ask(&url, "0.5.0", &after, "0.5.0"),
            (true, None),
            "signed by the dropped key"
        );
    }

    const FIXTURE: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/signed-update/nova.json"
    ));
    const FIXTURE_SIG: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/signed-update/nova.json.sig"
    ));

    #[test]
    fn a_manifest_the_release_script_signed_verifies_here() {
        assert!(ok(FIXTURE, FIXTURE_SIG, &[&test_key()]));
        assert!(!ok(FIXTURE, FIXTURE_SIG, &[&other_key()]));
        let text = std::str::from_utf8(FIXTURE).unwrap();
        assert!(parse_manifest(text, "aarch64-apple-darwin")
            .unwrap()
            .is_some());
    }

    #[test]
    fn a_malformed_or_wrong_length_signature_verifies_nothing() {
        let sig = FIXTURE_SIG.trim();
        assert!(ok(FIXTURE, sig, &[&test_key()]), "the control");
        let raw = unhex::<64>(sig).unwrap();
        // S plus the group order: the same signature, not in canonical form.
        let order: [u16; 32] = [
            0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9,
            0xde, 0x14, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
        ];
        let (mut high, mut carry) = (raw, 0);
        for (s, l) in high[32..].iter_mut().zip(order) {
            let t = *s as u16 + l + carry;
            (*s, carry) = (t as u8, t >> 8);
        }
        let (cut, extra) = (&sig[..126], format!("{sig}00"));
        let bad = [
            &sig[..127],
            cut,
            &extra,
            &format!("g{}", &sig[1..]),
            "",
            &hex(&high),
        ];
        for bad in bad {
            assert!(!ok(FIXTURE, bad, &[&test_key()]), "{bad}");
        }
        assert!(
            !verify_manifest(FIXTURE, &raw, &[&key_hex(&test_key())]),
            "the bytes themselves"
        );
    }

    /// splitmix64: the generated feeds come from fixed seeds.
    fn next(s: &mut u64) -> u64 {
        *s = s.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = *s;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Kind {
        Good,
        NoManifest,
        NoPlatform,
        Unlisted,
        NoSig,
        Malformed,
        Short,
        Tampered,
        OtherBytes,
        NoPrefix,
        Unreadable,
    }
    use Kind::*;
    const KINDS: [Kind; 11] = [
        Good, NoManifest, NoPlatform, Unlisted, NoSig, Malformed, Short, Tampered, OtherBytes,
        NoPrefix, Unreadable,
    ];
    const RUNNING: &str = "0.3.0";

    /// A generated feed and what its generator knows: the releases signed right, whether a release that is not history
    /// fails, and every release its manifests name, as a window could hand one back.
    #[derive(Default)]
    struct Feed {
        url: String,
        kinds: Vec<(Kind, bool)>,
        good: Vec<Release>,
        failing: bool,
        unreadable: bool,
        named: Vec<Release>,
    }

    fn feed(seed: u64, d: &Path, archive: &Path) -> Feed {
        let (mut s, mut f, mut entries) = (seed, Feed::default(), Vec::new());
        let (sum, size) = (sha(&read(archive)), read(archive).len());
        let dir = d.join(format!("feed-{seed}"));
        std::fs::create_dir_all(&dir).unwrap();
        let one = next(&mut s).is_multiple_of(5);
        let versions = [
            "0.2.1", "0.2.2", "0.2.3", "0.2.9", "0.3.0", "0.3.1", "0.4.0", "1.0.0",
        ];
        for j in 0..if one { 1 } else { 1 + next(&mut s) % 4 } {
            let version = versions[(next(&mut s) % 8) as usize];
            // Good about six times in sixteen, each other kind once; a one-manifest feed has its manifest.
            let kind = KINDS[(next(&mut s) % 16).saturating_sub(5) as usize];
            let kind = if one && kind == NoManifest {
                Good
            } else {
                kind
            };
            let triple = [platform(), "other-triple"][(kind == NoPlatform) as usize];
            let json = |notes: &str| {
                serde_json::json!({"version": version, "notes": notes,
                    "platforms": {triple: {"url": url(archive), "sha256": sum, "size": size}}})
                .to_string()
                .into_bytes()
            };
            let bytes = json(&format!("feed {seed} release {j}"));
            let served = [bytes.clone(), json(&format!("feed {seed} Release {j}"))]
                [(kind == Tampered) as usize]
                .clone();
            let m = dir.join(format!("{j}.json"));
            if !matches!(kind, Unreadable | NoManifest) {
                put(&m, &served);
                f.named.extend(
                    parse_manifest(std::str::from_utf8(&served).unwrap(), platform()).unwrap(),
                );
            }
            let good = sign(&test_key(), &bytes);
            let sig = match kind {
                Good | NoManifest | NoPlatform | Tampered | Unreadable => good,
                Unlisted => sign(&other_key(), &bytes),
                NoSig => String::new(),
                Malformed => "zz".repeat(64),
                Short => good[..126].to_string(),
                OtherBytes => sign(&test_key(), b"{}"),
                NoPrefix => hex(&test_key().sign(&bytes).to_bytes()),
            };
            if kind != NoSig {
                put(&sig_of(&m), sig);
            }
            let tag = match next(&mut s) % 8 {
                0 => "latest".to_string(),
                1 => format!("v{version}-rc.1"),
                _ => format!("v{version}"),
            };
            // History by the generator's own count: a whole version published before signing began.
            let old = ["v0.2.1", "v0.2.2"].contains(&tag.as_str());
            match kind {
                Good => f.good.extend(
                    parse_manifest(std::str::from_utf8(&bytes).unwrap(), platform()).unwrap(),
                ),
                NoPlatform => {}
                NoManifest => {}
                _ => f.failing |= one || !old,
            }
            f.unreadable |= one && kind == Unreadable;
            f.kinds.push((kind, old));
            entries.push((
                tag,
                vec![([MANIFEST, "notes.md"][(kind == NoManifest) as usize], m)],
            ));
        }
        let entries: Vec<_> = entries
            .iter()
            .map(|(t, a)| (t.as_str(), a.clone()))
            .collect();
        f.url = if one {
            url(&dir.join("0.json"))
        } else {
            list(&dir, &entries)
        };
        f
    }

    type Get<'a> = &'a dyn Fn(&Release, &Path, &mut dyn FnMut(u64, u64)) -> R<PathBuf>;
    type Put<'a> = &'a dyn Fn(&Path, &Path) -> R<PathBuf>;
    type Gate<'a> = (Get<'a>, Put<'a>);

    /// What the app did with a feed.
    struct Seen {
        checked: R<Checked>,
        state: Option<UpdateState>,
        moved: Vec<Release>,
        staged: Vec<Release>,
        stray_staged: bool,
    }

    /// The app with a check's answer: it downloads and stages what the card offers; then a window hands back every
    /// release the feed's manifests name (`all`), and a whole app folder nobody downloaded.
    fn act(f: &Feed, c: R<Checked>, data: &Path, stray: &Path, gate: Gate, all: bool) -> Seen {
        let ((get, stage), checked) = (gate, c);
        let state = checked
            .as_ref()
            .ok()
            .map(|c| UpdateState::from_checked(RUNNING, c));
        let offered = match &state {
            Some(UpdateState::Available { release, .. }) => vec![release.clone()],
            _ => Vec::new(),
        };
        let (mut moved, mut staged) = (Vec::new(), Vec::new());
        for r in offered
            .into_iter()
            .chain(f.named.iter().filter(|_| all).cloned())
        {
            let mut began = false;
            let got = get(&r, data, &mut |_, _| began = true);
            if began {
                moved.push(r.clone());
            }
            if got.is_ok_and(|p| stage(data, &p).is_ok()) {
                staged.push(r);
            }
        }
        let stray_staged = stage(data, stray).is_ok();
        Seen {
            checked,
            state,
            moved,
            staged,
            stray_staged,
        }
    }

    /// Every way `seen` breaks what must hold whatever the feed says.
    fn violations(f: &Feed, seen: &Seen) -> Vec<String> {
        let mut v = Vec::new();
        let unverified = |r: &&Release| !f.good.contains(r);
        for r in seen.moved.iter().chain(&seen.staged).filter(unverified) {
            let what = "downloaded or staged without verifying";
            v.push(format!("{} ({}) {what}", r.version, r.notes));
        }
        if seen.stray_staged {
            v.push("a folder no verified download made was staged".into());
        }
        let (state, refused) = (&seen.state, seen.state == Some(UpdateState::Refused));
        if f.unreadable && seen.checked.is_ok() {
            v.push("an unreadable feed answered".into());
        }
        if f.failing && !f.unreadable && !refused {
            v.push(format!("a failing release, and the state is {state:?}"));
        }
        let c = seen.checked.as_ref().ok();
        if c.is_some_and(|c| c.refused.is_some() && (c.newer.is_some() || !c.releases.is_empty())) {
            v.push("refused, and still offers".into());
        }
        if refused && !seen.moved.is_empty() {
            v.push("refused, and a download moved".into());
        }
        let above = |v: &&str| cmp_versions(v, RUNNING) == std::cmp::Ordering::Greater;
        let best = f
            .good
            .iter()
            .map(|r| r.version.as_str())
            .filter(above)
            .max_by(|a, b| cmp_versions(a, b));
        let offered = match &seen.state {
            Some(UpdateState::Available { release, .. }) => Some(release.version.as_str()),
            _ => None,
        };
        if !f.failing && !f.unreadable && offered != best {
            v.push(format!(
                "offered {offered:?}, the newest verified above {RUNNING} is {best:?}"
            ));
        }
        v
    }

    fn found(f: &Feed, seen: &Seen, what: &str) -> bool {
        violations(f, seen).iter().any(|v| v.contains(what))
    }

    const SEEDS: u64 = 48;

    #[test]
    fn whatever_the_feed_says_only_verified_releases_download_and_a_refusal_offers_nothing() {
        let d = tmp("feeds");
        let (archive, stray, keys) = (zip(&d, "feeds"), build(&d, "stray"), [key_hex(&test_key())]);
        let (mut refused, mut offered, mut quiet_history, mut kinds) = (0, 0, 0, Vec::new());
        for seed in 0..SEEDS {
            let f = feed(seed, &d, &archive);
            let checked = check_with(&f.url, RUNNING, &[keys[0].as_str()], FIRST_SIGNED);
            let data = d.join(format!("data-{seed}"));
            let seen = act(&f, checked, &data, &stray, (&download, &stage), true);
            let v = violations(&f, &seen);
            assert!(v.is_empty(), "seed {seed}: {v:?} {:?}", f.kinds);
            refused += (seen.state == Some(UpdateState::Refused)) as u32;
            offered += matches!(seen.state, Some(UpdateState::Available { .. })) as u32;
            let bad_history = f
                .kinds
                .iter()
                .any(|(k, h)| *h && !matches!(k, Good | NoPlatform | NoManifest));
            quiet_history += (!f.failing && bad_history) as u32;
            kinds.extend(f.kinds.iter().map(|(k, _)| *k));
        }
        assert!(
            refused * offered * quiet_history > 0,
            "each outcome: {refused} {offered} {quiet_history}"
        );
        assert!(
            KINDS.iter().all(|k| kinds.contains(k)),
            "every kind of release is generated"
        );
    }

    #[test]
    fn the_feed_property_catches_each_fix_removed() {
        let d = tmp("feeds-control");
        let (archive, stray, keys) = (zip(&d, "ctl"), build(&d, "stray"), [key_hex(&test_key())]);
        let (mut unverified, mut hidden, mut kept_offer) = (0, 0, 0);
        let above = |r: &&Release| cmp_versions(&r.version, RUNNING) == std::cmp::Ordering::Greater;
        for seed in 0..SEEDS {
            let f = feed(seed, &d, &archive);
            let data = d.join(format!("data-{seed}"));
            // Verification removed: every manifest read as before, downloaded and staged without a gate.
            let mut all = f.named.clone();
            all.sort_by(|a, b| cmp_versions(&b.version, &a.version));
            let old = Checked {
                newer: all.iter().find(above).cloned(),
                releases: all,
                refused: None,
            };
            let mark = |d: &Path, p: &Path| mark_pending(d, p, "9.9.9", "");
            let get = |r: &Release, d: &Path, p: &mut dyn FnMut(u64, u64)| {
                fetch(r, &Proof::default(), d, p)
            };
            let seen = act(&f, Ok(old), &data, &stray, (&get, &mark), false);
            unverified += found(&f, &seen, "without verifying") as u32;
            let Ok((signed, failed)) =
                read_feed(&f.url, platform(), &[keys[0].as_str()], FIRST_SIGNED)
            else {
                continue;
            };
            let releases: Vec<Release> = signed.into_iter().map(|(r, _)| r).collect();
            let newer = releases.iter().find(above).cloned();
            // The refusal ignored.
            let ignored = Checked {
                releases: releases.clone(),
                newer: newer.clone(),
                refused: None,
            };
            let seen = act(&f, Ok(ignored), &data, &stray, (&download, &stage), false);
            hidden += found(&f, &seen, "a failing release") as u32;
            // The offer kept while refused.
            let kept = Checked {
                releases,
                newer,
                refused: failed.then_some(REFUSED),
            };
            let seen = act(&f, Ok(kept), &data, &stray, (&download, &stage), false);
            kept_offer += found(&f, &seen, "still offers") as u32;
        }
        assert!(
            unverified > 0,
            "verification removed: an unverified download must be seen"
        );
        assert!(
            hidden > 0,
            "the refusal ignored: a failing feed that is not refused must be seen"
        );
        assert!(kept_offer > 0, "an offer kept while refused must be seen");
    }

    /// A stand-in `curl` first on PATH: each start is noted in `<dir>/started` and its pid in `<dir>/pid`. It exits at
    /// once, or with `FAKE_CURL_FOREVER` writes a byte every 100 ms where real curl would (the `-o` file, else stdout)
    /// until a write fails.
    #[cfg(unix)]
    fn fake_curl(dir: &Path) -> std::ffi::OsString {
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let curl = bin.join("curl");
        put(
            &curl,
            format!(
                "#!/bin/sh\necho \"$*\" >> '{d}/started'\necho $$ > '{d}/pid'\n[ -n \"$FAKE_CURL_FOREVER\" ] || exit 22\n\
                 out=\nwhile [ $# -gt 0 ]; do [ \"$1\" = -o ] && out=$2; shift; done\n\
                 while :; do\n  if [ -n \"$out\" ]; then printf x >> \"$out\" || exit 1; else printf x || exit 1; fi\n  sleep 0.1\ndone\n",
                d = dir.display()
            ),
        );
        std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&path))).unwrap()
    }

    #[cfg(unix)]
    fn release_at(url: &str, size: u64) -> Release {
        Release {
            version: "9.0.0".into(),
            notes: String::new(),
            url: url.into(),
            sha256: String::new(),
            size,
        }
    }

    /// A walk on fakes (a debug profile) never reaches the update feed or a download on another machine: curl is not
    /// started for either. Control: a feed on this machine does start it.
    #[cfg(unix)]
    #[test]
    fn a_test_profile_never_starts_curl_for_another_machine() {
        let d = tmp("offline");
        std::env::set_var("PATH", fake_curl(&d));
        std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, d.join("profile"));
        let keys = [key_hex(&test_key())];
        let keys = [keys[0].as_str()];
        let _ = check_with(
            "https://api.example.com/repos/x/y/releases",
            "0.2.0",
            &keys,
            FIRST_SIGNED,
        );
        let far = release_at("https://downloads.example.com/nova.zip", 1);
        let e = fetch_into(
            &far,
            &Proof::default(),
            &d.join("a.part"),
            &d.join("a"),
            &mut |_, _| {},
        )
        .unwrap_err();
        assert_eq!(e, OFF_MACHINE);
        assert!(
            !d.join("started").exists(),
            "curl started for another machine"
        );
        let _ = check_with("https://127.0.0.1:9/releases", "0.2.0", &keys, FIRST_SIGNED);
        assert!(
            d.join("started").exists(),
            "control: a feed on this machine is asked"
        );
    }

    /// When the app ends mid-download (quit, crash, killed), the curl it started stops too, instead of downloading on
    /// for up to ten minutes with nobody to use the file.
    #[cfg(unix)]
    #[test]
    fn a_download_stops_when_the_app_does() {
        const NAME: &str = "update::tests::a_download_stops_when_the_app_does";
        if let Some(d) = std::env::var_os("NOVA_TEST_DOWNLOADER") {
            let d = PathBuf::from(d);
            let r = release_at("https://127.0.0.1:9/nova.zip", 1 << 30);
            let _ = fetch_into(
                &r,
                &Proof::default(),
                &d.join("a.part"),
                &d.join("a"),
                &mut |_, _| {},
            );
            return;
        }
        let d = tmp("orphan");
        let mut app = std::process::Command::new(std::env::current_exe().unwrap());
        sequence_core::process::hide_console(&mut app);
        let mut app = app
            .args([NAME, "--exact", "--nocapture"])
            .env("NOVA_TEST_DOWNLOADER", &d)
            .env("FAKE_CURL_FOREVER", "1")
            .env("PATH", fake_curl(&d))
            .env_remove(seq_vault::DEBUG_PROFILE_VAR)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = || {
            std::fs::read_to_string(d.join("pid"))
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let until = std::time::Instant::now() + Duration::from_secs(30);
        while pid().is_empty() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        let pid = pid();
        assert!(!pid.is_empty(), "the download started curl");
        let written = || std::fs::metadata(d.join("a.part")).is_ok_and(|m| m.len() > 0);
        while !written() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(written(), "the download is under way");
        app.kill().unwrap();
        app.wait().unwrap();
        let kill = |signal: &str| {
            let mut c = std::process::Command::new("kill");
            sequence_core::process::hide_console(&mut c);
            c.args([signal, &pid])
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        let alive = || kill("-0");
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while alive() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        let orphan = alive();
        if orphan {
            kill("-9");
        }
        assert!(!orphan, "curl outlived the app that started it");
    }
}
