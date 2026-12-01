use seq_clis::codex_managed::{
    asset_name, install_codex, managed_directory, parse_sha256sums, release_url,
    resolve_managed_codex, target, CodexRelease,
};
use seq_clis::{overlay_managed, BinaryHttp, Http, Result};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn tempdir(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let p = std::env::temp_dir().join(format!(
        "seq-codex-managed-{}-{}-{}-{name}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

struct FakeDownload(Vec<u8>);
impl Http for FakeDownload {
    fn get(&self, _url: &str) -> Result<String> {
        Err(seq_clis::Error::Http("unused".into()))
    }
}
impl BinaryHttp for FakeDownload {
    fn download(
        &self,
        _url: &str,
        destination: &Path,
        _max: u64,
        _t: Duration,
        _c: &AtomicBool,
        progress: &mut dyn FnMut(u64),
    ) -> Result<()> {
        std::fs::write(destination, &self.0)?;
        progress(self.0.len() as u64);
        Ok(())
    }
}

fn target_now() -> &'static str {
    target(std::env::consts::OS, std::env::consts::ARCH).expect("test platform")
}

fn fixture(version: &str, good: bool) -> Vec<u8> {
    let root = tempdir("fixture");
    let pkg = root.join("pkg");
    std::fs::create_dir_all(pkg.join("bin")).unwrap();
    std::fs::create_dir_all(pkg.join("codex-path")).unwrap();
    let manifest = serde_json::json!({
        "layoutVersion": if good { 1 } else { 2 },
        "version": version,
        "target": target_now(),
        "entrypoint": if cfg!(windows) { "bin/codex.exe" } else { "bin/codex" },
    });
    std::fs::write(
        pkg.join("codex-package.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    for rel in [
        if cfg!(windows) {
            "bin/codex.exe"
        } else {
            "bin/codex"
        },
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
        let p = pkg.join(rel);
        std::fs::write(&p, b"x").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let archive = root.join("package.tar.gz");
    let mut tar = std::process::Command::new("tar");
    sequence_core::process::hide_console(&mut tar);
    let status = tar
        .args(["-czf"])
        .arg(&archive)
        .arg("-C")
        .arg(&pkg)
        .args(["bin", "codex-path", "codex-package.json"])
        .status()
        .unwrap();
    assert!(status.success());
    let bytes = std::fs::read(&archive).unwrap();
    let _ = std::fs::remove_dir_all(root);
    bytes
}

fn release_for(bytes: &[u8], version: &str) -> CodexRelease {
    CodexRelease {
        version: version.into(),
        target: target_now().into(),
        url: release_url(version, target_now()),
        sha256: sha256(bytes),
        bytes: Some(bytes.len() as u64),
    }
}

#[test]
fn target_matrix_urls_and_checksum_parser_match_the_upstream_contract() {
    assert_eq!(target("macos", "aarch64"), Some("aarch64-apple-darwin"));
    assert_eq!(target("macos", "x86_64"), Some("x86_64-apple-darwin"));
    assert_eq!(
        target("linux", "aarch64"),
        Some("aarch64-unknown-linux-musl")
    );
    assert_eq!(target("linux", "x86_64"), Some("x86_64-unknown-linux-musl"));
    assert_eq!(
        target("windows", "aarch64"),
        Some("aarch64-pc-windows-msvc")
    );
    assert_eq!(target("windows", "x86_64"), Some("x86_64-pc-windows-msvc"));
    assert_eq!(
        asset_name("x86_64-pc-windows-msvc"),
        "codex-package-x86_64-pc-windows-msvc.tar.gz"
    );
    assert_eq!(
        release_url("0.166.0", "aarch64-apple-darwin"),
        "https://github.com/openai/codex/releases/download/rust-v0.166.0/codex-package-aarch64-apple-darwin.tar.gz"
    );
    let upper = "A".repeat(64);
    let lower = "b".repeat(64);
    let parsed = parse_sha256sums(&format!("{upper} *one.tar.gz\n{lower}  two.tar.gz\n"));
    assert_eq!(parsed["one.tar.gz"], "a".repeat(64));
    assert_eq!(parsed["two.tar.gz"], lower);
}

fn install(base: &Path, bytes: &[u8], version: &str) {
    let rel = release_for(bytes, version);
    install_codex(
        &FakeDownload(bytes.to_vec()),
        base,
        &rel,
        &AtomicBool::new(false),
        &|_, _| Ok(()),
        &mut |_| {},
    )
    .unwrap();
}

#[test]
fn valid_package_installs_and_is_resolved_only_without_a_local_codex() {
    let base = tempdir("base");
    let bytes = fixture("0.166.0", true);
    install(&base, &bytes, "0.166.0");
    let managed = resolve_managed_codex(&managed_directory(&base))
        .unwrap()
        .unwrap();
    assert_eq!(managed.version.as_deref(), Some("0.166.0"));
    assert!(managed.executable_path.is_file());

    let overlaid = overlay_managed(vec![], &base);
    assert!(overlaid
        .iter()
        .any(|d| d.kind == "codex" && d.path == managed.executable_path));
    let local = sequence_core::detect::DetectedCli {
        kind: "codex".into(),
        name: "Codex".into(),
        path: PathBuf::from(if cfg!(windows) {
            "C:\\local\\codex.exe"
        } else {
            "/usr/local/bin/codex"
        }),
    };
    let overlaid = overlay_managed(vec![local.clone()], &base);
    assert_eq!(overlaid, vec![local]);
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn checksum_and_size_failures_leave_the_prior_active_install_untouched() {
    let base = tempdir("base");
    let good = fixture("0.166.0", true);
    install(&base, &good, "0.166.0");
    let active_path = managed_directory(&base).join("active.json");
    let before = std::fs::read(&active_path).unwrap();

    let bad = fixture("0.167.0", true);
    let mut rel = release_for(&bad, "0.167.0");
    rel.sha256
        .replace_range(63.., if rel.sha256.ends_with('0') { "1" } else { "0" });
    let err = install_codex(
        &FakeDownload(bad.clone()),
        &base,
        &rel,
        &AtomicBool::new(false),
        &|_, _| Ok(()),
        &mut |_| {},
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("checksum"), "{err}");
    assert_eq!(std::fs::read(&active_path).unwrap(), before);

    let mut rel = release_for(&bad, "0.167.0");
    rel.bytes = Some(rel.bytes.unwrap() + 1);
    let err = install_codex(
        &FakeDownload(bad),
        &base,
        &rel,
        &AtomicBool::new(false),
        &|_, _| Ok(()),
        &mut |_| {},
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("checksum"), "{err}");
    assert_eq!(std::fs::read(&active_path).unwrap(), before);
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn unsafe_archive_member_names_are_rejected_before_extraction() {
    use seq_clis::codex_managed::valid_archive_member_name as valid;
    assert!(!valid("../x"));
    assert!(!valid("/tmp/x"));
    assert!(!valid("a//x"));
    assert!(!valid("./x"));
    assert!(!valid("a/./x"));
    assert!(!valid("a\\x"));
    assert!(!valid("a/:x"));
    assert!(!valid(""));
    assert!(valid("bin/codex"));
}

#[cfg(unix)]
#[test]
fn symlink_archive_entries_are_rejected_before_extraction() {
    let root = tempdir("symlink-fixture");
    let pkg = root.join("pkg");
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::write(pkg.join("target"), b"x").unwrap();
    std::os::unix::fs::symlink("target", pkg.join("link")).unwrap();
    let archive = root.join("bad.tar.gz");
    let mut tar = std::process::Command::new("tar");
    sequence_core::process::hide_console(&mut tar);
    let status = tar
        .args(["-czf"])
        .arg(&archive)
        .arg("-C")
        .arg(&pkg)
        .args(["target", "link"])
        .status()
        .unwrap();
    assert!(status.success());
    let bytes = std::fs::read(&archive).unwrap();
    let base = tempdir("base");
    let rel = release_for(&bytes, "0.166.0");
    let err = install_codex(
        &FakeDownload(bytes),
        &base,
        &rel,
        &AtomicBool::new(false),
        &|_, _| Ok(()),
        &mut |_| {},
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("link") || err.contains("special"), "{err}");
    assert!(!managed_directory(&base).join("active.json").exists());
    let _ = std::fs::remove_dir_all(root);
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn wrong_package_layout_is_rejected_before_publication() {
    let base = tempdir("base");
    let bytes = fixture("0.166.0", false);
    let rel = release_for(&bytes, "0.166.0");
    let err = install_codex(
        &FakeDownload(bytes),
        &base,
        &rel,
        &AtomicBool::new(false),
        &|_, _| Ok(()),
        &mut |_| {},
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("layout"), "{err}");
    assert!(!managed_directory(&base).join("active.json").exists());
    let _ = std::fs::remove_dir_all(base);
}
