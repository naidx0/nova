use seq_clis::antigravity::{parse_release, target, AntigravityAssetFormat};

fn sha(ch: char) -> String {
    ch.to_string().repeat(128)
}

fn manifest(version: &str, url: &str, sha: &str) -> String {
    serde_json::json!({"version": version, "url": url, "sha512": sha}).to_string()
}

#[test]
fn target_matrix_matches_the_published_runtime_names() {
    assert_eq!(
        target("macos", "x86_64", false).as_deref(),
        Some("darwin_amd64")
    );
    assert_eq!(
        target("macos", "aarch64", false).as_deref(),
        Some("darwin_arm64")
    );
    assert_eq!(
        target("linux", "x86_64", false).as_deref(),
        Some("linux_amd64")
    );
    assert_eq!(
        target("linux", "x86_64", true).as_deref(),
        Some("linux_amd64_musl")
    );
    assert_eq!(
        target("linux", "aarch64", true).as_deref(),
        Some("linux_arm64_musl")
    );
    assert_eq!(
        target("windows", "aarch64", false).as_deref(),
        Some("windows_arm64")
    );
    assert_eq!(target("plan9", "x86_64", false), None);
    assert_eq!(target("linux", "arm", false), None);
}

#[test]
fn a_valid_manifest_parses_for_each_asset_shape() {
    let mac = parse_release(
        &manifest(
            "1.2.3",
            "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.2.3-12345/darwin-x64/cli_mac_x64.tar.gz",
            &sha('A'),
        ),
        "macos",
        "x86_64",
        false,
    )
    .unwrap();
    assert_eq!(mac.version, "1.2.3");
    assert_eq!(mac.sha512, sha('a'));
    assert_eq!(mac.executable_name, "antigravity");
    assert_eq!(mac.format, AntigravityAssetFormat::TarGzExecutable);

    let win = parse_release(
        &manifest(
            "1.2.3",
            "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.2.3-9/windows-arm/cli_windows_arm64.exe",
            &sha('b'),
        ),
        "windows",
        "aarch64",
        false,
    )
    .unwrap();
    assert_eq!(win.executable_name, "agy.exe");
    assert_eq!(win.format, AntigravityAssetFormat::Executable);
}

#[test]
fn malformed_manifest_fields_are_rejected() {
    let good = "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.2.3-12345/darwin-x64/cli_mac_x64.tar.gz";
    let sum = sha('a');
    for (version, sum, url, why) in [
        ("1.2", sum.as_str(), good, "version is not semver"),
        ("1.2.3", "abc", good, "sha is not 128 hex"),
        ("1.2.3", sum.as_str(), "https://example.com/antigravity-cli/1.2.3-12345/darwin-x64/cli_mac_x64.tar.gz", "wrong host"),
        ("1.2.3", sum.as_str(), "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.2.3-12345/darwin-x64/evil.tar.gz", "wrong asset filename"),
        ("1.2.3", sum.as_str(), "https://storage.googleapis.com/antigravity-public/antigravity-cli/1.2.3-x/darwin-x64/cli_mac_x64.tar.gz", "suffix is not digits"),
    ] {
        assert!(parse_release(&manifest(version, url, sum), "macos", "x86_64", false).is_err(), "{why}");
    }
}
