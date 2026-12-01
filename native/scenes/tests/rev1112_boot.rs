//! Review of PR 1112 (1098), item 4, on a test boot: its own process, because a test boot makes every Install in the
//! process run its fake. PATH is one folder of fakes under the real installers' names, so no real installer can start
//! even where the fix is missing.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use nova_data::testing::TestDir;
use nova_scenes::pages::settings::clis;

fn fake(dir: &Path, name: &str, marker: &Path) {
    let p = dir.join(name);
    std::fs::write(&p, format!("#!/bin/sh\necho {name} >> '{}'\n", marker.display())).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn ran(marker: &Path) -> String {
    std::fs::read_to_string(marker).unwrap_or_default()
}

/// Item 4, fixed: the fake applies where the install runs, not where the offer is made. A hand-built offer (the
/// onboarding install scene's `winget install --id Anthropic.ClaudeCode`) and every listed offer run the test boot's
/// fake, never the installer PATH names; the fake is what runs (positive control: planted, it runs).
#[test]
fn a_scene_fixture_offer_runs_the_fake_on_a_test_boot() {
    nova_data::testing::isolate();
    let root = TestDir::new(format!("rev1112-scene-{}", std::process::id()));
    let marker = root.join("marker");
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for n in ["npm", "brew", "winget"] {
        fake(&bin, n, &marker);
    }
    std::env::set_var("PATH", &bin);
    let claude = nova_scenes::pages::foundations::onboarding::scene_clis("i-onboarding-install").into_iter().find(|c| c.kind == "claude").unwrap();
    let argv = claude.install.clone().unwrap().argv().unwrap().to_vec();
    assert_eq!(argv[0], "winget", "the offer keeps its own command: {argv:?}");
    let err = clis::install(&claude).expect_err("the test boot's fake is not there: the install fails closed");
    assert!(err.contains("is not on this computer"), "{err}");
    assert!(ran(&marker).is_empty(), "the scene's Install ran nothing PATH names: {:?}", ran(&marker));
    let listed: Vec<_> = clis::known().into_iter().filter(|c| c.install.is_some()).collect();
    assert!(!listed.is_empty(), "the PATH fakes make the listing offer Install");
    for c in &listed {
        assert!(clis::install(c).is_err(), "{} failed closed", c.kind);
    }
    assert!(ran(&marker).is_empty(), "no listed Install ran what PATH names: {:?}", ran(&marker));
    let planted = nova_data::testing::fake_installer().expect("a test boot names the fake installer");
    fake(planted.parent().unwrap(), planted.file_name().unwrap().to_str().unwrap(), &marker);
    clis::install(&claude).expect("the planted fake ran");
    assert_eq!(ran(&marker).trim(), "no-installer", "the boot's fake is what runs");
    let managed = listed.iter().find(|c| matches!(c.install, Some(clis::Install::Managed { .. }))).expect("a managed offer is listed on this desktop target");
    clis::install(managed).expect("a managed install runs the same planted fake, never the network");
    assert_eq!(ran(&marker).lines().count(), 2, "the command and managed installs each ran only the fake: {:?}", ran(&marker));
}
