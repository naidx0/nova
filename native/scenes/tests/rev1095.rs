//! Reviewer tests for PR 1095 (issue 1038), written from the done-when before reading the builder's tests.
//! Never a real installer: every install command here is `sh -c` on a scratch file, or a program on no PATH.
//! No test here boots a back end: a test boot makes every Install in the process run its fake (1098), and these run
//! their own `sh` offers. The one that needs a back end is in agent_page.rs.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_scenes::pages::settings::clis::{self, Cli, Install, SignIn};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn cli(kind: &str, name: &str, path: Option<&str>, install: Option<Install>) -> Cli {
    Cli { kind: kind.into(), name: name.to_string().into(), path: path.map(Into::into), version: None, sign_in: SignIn::SignedIn, account: None, env: vec![], cwd: None, install }
}

fn sh(script: String) -> Install {
    Install::Command { argv: vec!["sh".into(), "-c".into(), script], method: "npm" }
}

/// An install that appends a line to `count`. Windows runs installs as `cmd /c "<argv joined>"` in a window of their
/// own, so there it is a script with no argument to quote.
fn counted(count: &std::path::Path) -> Install {
    if cfg!(windows) {
        // Named without its extension: the PATH check and cmd both find `install.cmd` from it.
        let script = count.with_file_name("install");
        std::fs::write(script.with_extension("cmd"), format!("@echo x>>\"{}\"\r\n", count.display())).unwrap();
        return Install::Command { argv: vec![script.display().to_string()], method: "npm" };
    }
    sh(format!("echo x >> '{}'", count.display()))
}

/// An install that fails. On Windows a failed install keeps its window open for the person to read (`|| pause`), so
/// there the installer is a program on no PATH, refused before any window opens; both say the install did not finish.
fn failing() -> Install {
    if cfg!(windows) {
        return Install::Command { argv: vec!["no-such-installer-1095".into()], method: "npm" };
    }
    sh("exit 3".into())
}

fn scratch(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("rev1095-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn open_agents(cx: &mut TestAppContext, list: Vec<Cli>) -> (gpui::Entity<clis::Clis>, &mut VisualTestContext) {
    let e = cx.update(|cx| {
        nova_kit::theme::init(cx);
        clis::set(cx, list)
    });
    let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage("agents".into()), Chrome::Mac));
    vcx.run_until_parked();
    (e, vcx)
}

fn toasts(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts().into_iter().map(|t| t.to_string()).collect())
}

/// Two quick Installs (no frame between them) start one install, the row waits while it runs, and the pill comes back
/// after it ends (the program is still missing here: the fake installs nothing).
#[gpui::test]
fn two_quick_installs_start_one(cx: &mut TestAppContext) {
    let d = scratch("twice");
    let count = d.join("count");
    let c = cli("codex", "Codex", None, Some(counted(&count)));
    let (e, cx) = open_agents(cx, vec![cli("claude", "Claude Code", Some("/x/claude"), None), c.clone()]);
    assert!(cx.debug_bounds("agent-install-1").is_some(), "Install drawn first");
    cx.update(|_, cx| {
        clis::install_and_check(c.clone(), cx);
        clis::install_and_check(c.clone(), cx);
    });
    // Whatever drew in between, the second press was refused while the first was in flight.
    cx.run_until_parked();
    let n = std::fs::read_to_string(&count).unwrap_or_default().lines().count();
    assert_eq!(n, 1, "one install for two quick presses");
    assert!(cx.update(|_, cx| e.read(cx).installing.is_empty()), "Installing clears when it ends");
    assert!(cx.debug_bounds("agent-install-1").is_some(), "Install is offered again (still missing)");
    assert!(!toasts(cx).iter().any(|t| t.contains("did not finish")), "a success says no failure: {:?}", toasts(cx));
    let _ = std::fs::remove_dir_all(&d);
}

/// While the install is in flight the row shows no pill (it says Installing), from the click's own frame.
#[gpui::test]
fn the_row_waits_while_installing(cx: &mut TestAppContext) {
    let c = cli("codex", "Codex", None, Some(sh("true".into())));
    let (e, cx) = open_agents(cx, vec![c.clone()]);
    cx.update(|_, cx| clis::install_and_check(c.clone(), cx));
    assert_eq!(cx.update(|_, cx| e.read(cx).installing.clone()), vec!["codex".to_string()]);
    // A redraw before the background task runs: the pill must be gone.
    cx.update(|window, _| window.refresh());
    cx.update(|window, cx| {
        let _ = window.draw(cx);
    });
    assert!(cx.debug_bounds("agent-install-0").is_none(), "no second Install while one runs");
    cx.run_until_parked();
    // Without a back end there is no post-install check, whose end redraws the windows in the app; a notify on the
    // Clis entity alone does not redraw this page (measured: see the LOW in the review). Redraw as that check would.
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-install-0").is_some(), "back after it ends");
}

/// A failing install says so in plain words and the pill comes back.
#[gpui::test]
fn a_failed_install_says_so_and_offers_again(cx: &mut TestAppContext) {
    let c = cli("codex", "Codex", None, Some(failing()));
    let (e, cx) = open_agents(cx, vec![c]);
    let pill = cx.debug_bounds("agent-install-0").expect("Install drawn");
    cx.simulate_click(pill.center(), Modifiers::none());
    cx.run_until_parked();
    let t = toasts(cx);
    assert!(t.iter().any(|t| t.contains("install did not finish")), "failure toast: {t:?}");
    assert!(cx.update(|_, cx| e.read(cx).installing.is_empty()));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-install-0").is_some(), "Install comes back after a failure");
}

/// No installer known: "Not installed", no pill; while the first check runs: no pill either.
#[gpui::test]
fn no_installer_no_pill_and_none_while_checking(cx: &mut TestAppContext) {
    let (e, cx) = open_agents(cx, vec![cli("grok", "Grok", None, None), cli("codex", "Codex", None, Some(sh("true".into())))]);
    assert!(cx.debug_bounds("agent-install-0").is_none(), "no installer, no Install");
    assert!(cx.debug_bounds("agent-install-1").is_some());
    cx.update(|_, cx| e.update(cx, |c, cx| {
        c.checked = false;
        cx.notify();
    }));
    cx.run_until_parked();
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    let after_refresh = cx.debug_bounds("agent-install-1").is_none();
    assert!(after_refresh, "Checking: no Install");
}

// 1098 (builder's tests, below the reviewer's): the page redraws on the install's own start and end, not on a click.

/// An install started by action, not a click: the next frame shows Installing… with no pill, and the frame after the
/// install ends offers Install again, with no hand-made redraw in between.
#[gpui::test]
fn an_install_started_by_action_redraws_at_start_and_end(cx: &mut TestAppContext) {
    let c = cli("codex", "Codex", None, Some(sh("true".into())));
    let (_e, cx) = open_agents(cx, vec![c.clone()]);
    assert!(cx.debug_bounds("agent-install-0").is_some(), "Install drawn first");
    cx.update(|_, cx| clis::install_and_check(c.clone(), cx));
    assert!(cx.debug_bounds("agent-installing-0").is_some(), "the next frame says Installing");
    assert!(cx.debug_bounds("agent-install-0").is_none(), "and draws no Install");
    assert!(cx.debug_bounds("agent-install-cancel-0").is_none(), "a package-manager install has no managed operation to cancel");
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-installing-0").is_none(), "Installing goes when it ends");
    assert!(cx.debug_bounds("agent-install-0").is_some(), "Install is offered again (still missing)");
}

/// Only Sequence's managed install operation can be cancelled; the row does not offer a dead Cancel for brew, npm or winget.
#[gpui::test]
fn only_a_managed_install_draws_cancel(cx: &mut TestAppContext) {
    let c = cli("antigravity", "Antigravity", None, Some(clis::Install::Managed { provider: "antigravity".into(), method: "Sequence" }));
    let (e, cx) = open_agents(cx, vec![c]);
    cx.update(|_, cx| e.update(cx, |c, cx| {
        c.installing.push("antigravity".into());
        cx.notify();
    }));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-installing-0").is_some(), "the row says Installing");
    assert!(cx.debug_bounds("agent-install-cancel-0").is_some(), "the managed operation can be cancelled");
}
