use seq_clis::antigravity::{
    inspect_antigravity_release, install_antigravity, managed_directory,
    resolve_managed_antigravity, AntigravityAssetFormat, AntigravityReleaseAsset,
};
use seq_clis::managed::Inspection;
use seq_clis::{BinaryHttp, Http, Result};
use sha2::{Digest, Sha512};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

fn sha512(bytes: &[u8]) -> String {
    Sha512::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn tempdir(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let p = std::env::temp_dir().join(format!(
        "seq-ag-install-{}-{}-{}-{name}",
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

struct FakeDownload {
    bytes: Vec<u8>,
}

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
        _max_bytes: u64,
        _timeout: Duration,
        _cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64),
    ) -> Result<()> {
        std::fs::write(destination, &self.bytes)?;
        progress(self.bytes.len() as u64);
        Ok(())
    }
}

fn tar_gz_with_antigravity(contents: &[u8]) -> Vec<u8> {
    let root = tempdir("tar");
    std::fs::write(root.join("antigravity"), contents).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            root.join("antigravity"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    let archive = root.join("a.tar.gz");
    let mut tar = std::process::Command::new("tar");
    sequence_core::process::hide_console(&mut tar);
    let status = tar
        .args(["-czf"])
        .arg(&archive)
        .arg("-C")
        .arg(&root)
        .arg("antigravity")
        .status()
        .unwrap();
    assert!(status.success());
    let bytes = std::fs::read(&archive).unwrap();
    let _ = std::fs::remove_dir_all(root);
    bytes
}

fn asset(bytes: &[u8], version: &str) -> AntigravityReleaseAsset {
    AntigravityReleaseAsset {
        version: version.into(),
        url: "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.2.3-12345/darwin-arm/cli_mac_arm64.tar.gz".into(),
        sha512: sha512(bytes),
        executable_name: "antigravity",
        format: AntigravityAssetFormat::TarGzExecutable,
    }
}

fn install_ok(base: &Path, bytes: &[u8], version: &str) -> AntigravityReleaseAsset {
    let a = asset(bytes, version);
    let http = FakeDownload {
        bytes: bytes.to_vec(),
    };
    install_antigravity(
        &http,
        base,
        &a,
        &AtomicBool::new(false),
        &|_, _| Ok(()),
        &mut |_| {},
    )
    .unwrap();
    a
}

#[test]
fn a_verified_release_is_staged_published_and_resolved() {
    let base = tempdir("base");
    let bytes = tar_gz_with_antigravity(b"fake antigravity");
    let a = install_ok(&base, &bytes, "1.2.3");
    let id = &a.sha512[..64];
    let managed = managed_directory(&base).unwrap();
    let release = managed.join("versions").join(id);
    assert!(release.join("antigravity").is_file());
    assert!(release.join(".install-complete.json").is_file());
    assert!(!release.join("download").exists());
    assert_eq!(
        std::fs::read(release.join("antigravity")).unwrap(),
        b"fake antigravity"
    );
    let active: serde_json::Value =
        serde_json::from_slice(&std::fs::read(managed.join("active.json")).unwrap()).unwrap();
    assert_eq!(active["releaseId"], id);
    let resolved = resolve_managed_antigravity(&managed).unwrap().unwrap();
    assert_eq!(resolved.version.as_deref(), Some("1.2.3"));
    assert!(matches!(
        inspect_antigravity_release(&managed, id),
        Inspection::Valid(_)
    ));
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn checksum_and_validation_failures_leave_the_prior_active_release_untouched() {
    let base = tempdir("base");
    let good_bytes = tar_gz_with_antigravity(b"good");
    let good = install_ok(&base, &good_bytes, "1.2.3");
    let managed = managed_directory(&base).unwrap();
    let before = std::fs::read(managed.join("active.json")).unwrap();

    let bad_bytes = tar_gz_with_antigravity(b"bad");
    let mut wrong = asset(&bad_bytes, "1.2.4");
    wrong.sha512.replace_range(
        127..,
        if wrong.sha512.ends_with('0') {
            "1"
        } else {
            "0"
        },
    );
    let err = install_antigravity(
        &FakeDownload {
            bytes: bad_bytes.clone(),
        },
        &base,
        &wrong,
        &AtomicBool::new(false),
        &|_, _| Ok(()),
        &mut |_| {},
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("checksum"), "{err}");
    assert_eq!(std::fs::read(managed.join("active.json")).unwrap(), before);

    let next = asset(&bad_bytes, "1.2.4");
    let err = install_antigravity(
        &FakeDownload { bytes: bad_bytes },
        &base,
        &next,
        &AtomicBool::new(false),
        &|_, _| Err("not the right runtime".into()),
        &mut |_| {},
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("not the right runtime"), "{err}");
    assert_eq!(std::fs::read(managed.join("active.json")).unwrap(), before);
    let resolved = resolve_managed_antigravity(&managed).unwrap().unwrap();
    assert_eq!(
        resolved.managed_version_directory.unwrap(),
        managed.join("versions").join(&good.sha512[..64])
    );
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn reinstalling_the_same_release_republishes_without_downloading_when_valid() {
    let base = tempdir("base");
    let bytes = tar_gz_with_antigravity(b"same");
    let a = install_ok(&base, &bytes, "1.2.3");
    struct NoDownload;
    impl Http for NoDownload {
        fn get(&self, _url: &str) -> Result<String> {
            panic!("no manifest fetch is part of this test")
        }
    }
    impl BinaryHttp for NoDownload {
        fn download(
            &self,
            _url: &str,
            _d: &Path,
            _m: u64,
            _t: Duration,
            _c: &AtomicBool,
            _p: &mut dyn FnMut(u64),
        ) -> Result<()> {
            panic!("an intact release must not download again")
        }
    }
    install_antigravity(
        &NoDownload,
        &base,
        &a,
        &AtomicBool::new(false),
        &|_, _| Ok(()),
        &mut |_| {},
    )
    .unwrap();
    let _ = std::fs::remove_dir_all(base);
}
