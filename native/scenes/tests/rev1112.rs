//! Review of PR 1112 (1098), security lens. Written before reading the builder's tests.
//!
//! Every program these tests let an Install click start is a fake shell script in a test-owned folder that only
//! appends a word to a marker file. PATH is pointed at that folder alone for the run, so `npm`, `brew`, `winget`
//! resolve to fakes and no real installer can start. All tests hold one lock: they change process-wide env.
//!
//! No test here boots a back end: a test boot makes every Install in the process run its fake (1098), and these tests
//! are about what runs without one. The test-boot case is in rev1112_boot.rs, its own process.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::testing::TestDir;
use nova_scenes::pages::settings::clis::{self, Cli, Install, SignIn};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

static ENV: Mutex<()> = Mutex::new(());

fn fake(dir: &Path, name: &str, marker: &Path) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, format!("#!/bin/sh\necho {name} >> '{}'\n", marker.display())).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn ran(marker: &Path) -> String {
    std::fs::read_to_string(marker).unwrap_or_default()
}

/// A fake bin folder holding fake installers under the real installers' names; PATH is that folder only.
fn fake_path(root: &Path, marker: &Path) -> PathBuf {
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for n in ["npm", "brew", "winget", "sequence-scene-installer"] {
        fake(&bin, n, marker);
    }
    std::env::set_var("PATH", &bin);
    bin
}

/// Item 1, fixed: no shipped code reads `SEQUENCE_TEST_INSTALLER`. In the lib as a dependency (integration tests link
/// it without cfg(test), the way the release app links it), setting it changes neither the offer nor what Install runs.
#[test]
fn the_env_var_has_no_effect_in_a_non_test_build() {
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let root = TestDir::new(format!("rev1112-env-{}", std::process::id()));
    let marker = root.join("marker");
    fake_path(&root, &marker);
    let evil = fake(&root, "evil", &marker);
    std::env::remove_var("SEQUENCE_TEST_INSTALLER");
    let without = clis::known().into_iter().find(|c| c.kind == "codex").expect("codex is known").install;
    std::env::set_var("SEQUENCE_TEST_INSTALLER", &evil);
    let codex = clis::known().into_iter().find(|c| c.kind == "codex").expect("codex is known");
    let inst = codex.install.clone().expect("an installer is on PATH (the fakes), so Install is offered");
    assert_eq!(Some(&inst), without.as_ref(), "the env var changed nothing in the offer");
    clis::install(&codex).expect("the offer's own program ran");
    let r = ran(&marker);
    assert!(!r.contains("evil"), "Install never runs the program the env var names: {r:?}");
    assert_eq!(r.trim(), inst.argv().unwrap()[0], "Install ran the offer's own program (its fake on PATH)");
    std::env::remove_var("SEQUENCE_TEST_INSTALLER");
}

/// Severity control for item 1: whoever sets this process's env can already set PATH, and a PATH entry alone makes
/// the same Install click run a program of their choice (here the fake `npm`), with no seam involved.
#[test]
fn path_alone_already_picks_the_install_program() {
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    std::env::remove_var("SEQUENCE_TEST_INSTALLER");
    let root = TestDir::new(format!("rev1112-path-{}", std::process::id()));
    let marker = root.join("marker");
    fake_path(&root, &marker);
    let cli = Cli {
        kind: "codex".into(),
        name: "Codex".into(),
        path: None,
        version: None,
        sign_in: SignIn::Unknown,
        account: None,
        env: vec![],
        cwd: None,
        install: Some(Install::Command { argv: ["npm", "install", "-g", "@openai/codex"].map(String::from).into(), method: "npm" }),
    };
    clis::install(&cli).expect("the PATH npm ran");
    assert_eq!(ran(&marker).trim(), "npm", "PATH alone chose the program");
}

fn open(cx: &mut TestAppContext, route: Route) -> &mut VisualTestContext {
    cx.update(nova_kit::theme::init);
    let (_view, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.run_until_parked();
    vcx
}

fn toasts(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts().into_iter().map(|t| t.to_string()).collect())
}

/// Item 2: the 608v scene's Install pill (the PR's placeholder) runs nothing where no program of that name is on PATH
/// (negative), and runs whatever is on PATH under that name where one is (positive): the bare name bypasses the seam.
#[gpui::test]
fn the_608v_install_placeholder_runs_only_a_program_on_path(cx: &mut TestAppContext) {
    let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let root = TestDir::new(format!("rev1112-608v-{}", std::process::id()));
    let marker = root.join("marker");
    let empty = root.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    std::env::set_var("PATH", &empty);
    let cx = open(cx, Route::SettingsPage("agents/versions".into()));
    let pill = (0..8).find_map(|i| cx.debug_bounds(Box::leak(format!("agent-install-{i}").into_boxed_str()))).expect("608v draws one Install pill");
    cx.simulate_click(pill.center(), Modifiers::none());
    cx.run_until_parked();
    assert!(ran(&marker).is_empty(), "nothing ran");
    assert!(toasts(cx).iter().any(|t| t.contains("install did not finish")), "it failed closed: {:?}", toasts(cx));
    fake_path(&root, &marker);
    cx.simulate_click(pill.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(ran(&marker).trim(), "sequence-scene-installer", "with that name on PATH the placeholder runs it");
}
