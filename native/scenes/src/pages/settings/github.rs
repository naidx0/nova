//! Settings > Source control: what this computer has for version control (git) and source control providers (GitHub
//! through `gh`), and per GitHub host: on or off, which `gh` login is active, switching between them, failed logins and
//! an environment variable that overrides them. Ported from T3 Code's source control settings
//! (`apps/web/src/components/settings/SourceControlSettings.tsx`, `SourceControlAccountSettings.tsx` and `.logic.ts`,
//! MIT, T3 Tools Inc.). The logic is theirs, the look is ours (BRAND.md): open rows on hairlines.
//!
//! The scan reads `git --version`, `gh --version` and `gh auth status` (never its token) on a background thread.
//! T3 pins an account per host and reads that account's token; Nova never asks gh for a token, so the pin is gh's own
//! active account and Switch runs `gh auth switch` (orchestrator's decision, Nov 22). A host switched off is saved in
//! the `source_control_hosts` setting, and Nova runs no gh for a repo whose `origin` is on it (`worktree::ship`).

use gpui::{div, App, AppContext as _, Div, Focusable as _, ElementId, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window};
use nova_data::seq_clis::{group_gh_accounts, GhAccount, HostAccounts};
use nova_kit::controls::{Button, Toggle};
use nova_kit::ActiveTheme;

use super::ui::{choice_of, column, lead, meta, open_section, row, ROW_PAD, SECTION_GAP};

/// One scan of this computer: each tool's version (`None` when it is not installed; `Some(None)` when it is but
/// printed no version), and gh's accounts.
#[derive(Clone)]
struct Scan {
    git: Option<Option<String>>,
    gh: Option<Option<String>>,
    accounts: Result<Vec<GhAccount>, String>,
    /// Signed in with the Nova GitHub App (a session is kept in the OS credential store).
    app: bool,
}

/// The Nova GitHub App sign-in as the page shows it (T3 Code's `SourceControlAppSignInSettings` states).
#[derive(Default)]
struct App_ {
    starting: bool,
    /// A started sign-in: the code to enter and where, until it is approved, denied, expires or is cancelled.
    waiting: Option<nova_data::seq_shell::github_app::Prompt>,
    cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    failed: Option<String>,
    /// Started from the first run's computer step, which turns peer chats on: once GitHub says yes, the
    /// notice is accepted so the node runs and this computer links to the person's others.
    link: bool,
}

/// What the page knows: `None` until the first scan is in.
struct Sc {
    scan: Option<Scan>,
    scanning: bool,
    /// The GitHub row's details (the account block) are open; closed at first, as in T3 Code.
    open: bool,
    /// Account names are shown; hidden by default, as in T3 Code.
    revealed: bool,
    /// The scenes' hosts switched off (the real ones are read from the settings).
    sample_off: Vec<String>,
    /// The scenes' added hosts (the app's live in `source_control_extra_hosts`).
    sample_extra: Vec<String>,
    /// The "+ Add host" field, `Some` while it is open.
    host_field: Option<gpui::Entity<nova_kit::controls::TextField>>,
    /// The scenes' "Commits & pull requests" mode and instructions (the real ones are read from the settings).
    sample_mode: String,
    sample_text: String,
    field: Option<gpui::Entity<nova_kit::controls::TextField>>,
    /// The scenes' "New worktrees start from origin".
    sample_from_origin: bool,
    /// The scenes' "Branch prefix" (the app's is `worktree_branch_prefix`), and its field kept across re-draws.
    sample_prefix: String,
    prefix_field: Option<gpui::Entity<nova_kit::controls::TextField>>,
    app: App_,
    /// The scenes' app sign-in (the real one is read with each scan).
    sample_app: bool,
    /// The sign-in runs on the sample even with a back end (a scene, or a test that asks).
    sample_flow: bool,
}

impl Default for Sc {
    fn default() -> Self {
        Self { scan: None, scanning: false, open: false, revealed: false, sample_off: vec!["ghe.example.com".into()], sample_extra: vec!["git.corp.example".into()], host_field: None, sample_mode: "custom".into(), sample_text: "Imperative subject. Say why.".into(), field: None, sample_from_origin: false, sample_prefix: "seq/".into(), prefix_field: None, app: App_::default(), sample_app: false, sample_flow: false }
    }
}

#[derive(Default)]
struct ScGlobal(Sc);
impl gpui::Global for ScGlobal {}

/// The scenes' accounts: github.com with two signed-in accounts (the second active) and one whose sign-in failed, and
/// a GitHub Enterprise host with one account, switched off.
pub fn sample() -> Vec<GhAccount> {
    let a = |host: &str, account: &str, active, authenticated| GhAccount { host: host.into(), account: account.into(), active, authenticated, env_var: None };
    vec![
        a("github.com", "jordan-lee", false, true),
        a("github.com", "jordan-work", true, true),
        a("github.com", "jordan-old", false, false),
        a("ghe.example.com", "jlee", true, true),
    ]
}

fn sample_scan() -> Scan {
    Scan { git: Some(Some("2.50.1".into())), gh: Some(Some("2.95.0".into())), accounts: Ok(sample()), app: false }
}

/// A tool's program: the one the person chose, else the first on PATH (with the user's own bin folders).
fn program(name: &str) -> Option<std::path::PathBuf> {
    use nova_data::sequence_core::detect;
    detect::program(name).or_else(|| {
        let path = nova_data::seq_clis::app_path();
        let dirs: Vec<_> = std::env::split_paths(&path).collect();
        detect::candidates(name, &dirs, cfg!(windows)).into_iter().find(|p| p.is_file())
    })
}

/// Scans again on a background thread; the windows redraw when it is in.
pub fn refresh(cx: &mut App) {
    if nova_data::api(cx).is_none() || cx.default_global::<ScGlobal>().0.scanning {
        return;
    }
    cx.global_mut::<ScGlobal>().0.scanning = true;
    let task = cx.background_executor().spawn(async move {
        let version = |p: &std::path::Path| nova_data::seq_clis::read_version(p, &[]);
        let git = program("git").map(|p| version(&p));
        let gh_bin = program("gh");
        let gh = gh_bin.as_deref().map(version);
        let accounts = match &gh_bin {
            Some(p) => nova_data::seq_clis::gh_accounts(p, &[]),
            None => Err("gh is not installed".to_string()),
        };
        let app = nova_data::seq_shell::github_app::here::signed_in();
        Scan { git, gh, accounts, app }
    });
    cx.spawn(async move |cx| {
        let got = task.await;
        cx.update(|cx| {
            let g = &mut cx.global_mut::<ScGlobal>().0;
            g.scan = Some(got);
            g.scanning = false;
            cx.refresh_windows();
        });
    })
    .detach();
}

fn switch(host: String, user: String, cx: &mut App) {
    if nova_data::api(cx).is_none() {
        return;
    }
    let task = cx.background_executor().spawn(async move {
        match program("gh") {
            Some(p) => nova_data::seq_clis::gh_switch(&p, &[], &host, &user),
            None => Err("gh is not installed".to_string()),
        }
    });
    cx.spawn(async move |cx| {
        let r = task.await;
        cx.update(|cx| {
            if let Err(e) = r {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not switch accounts").detail(e), cx);
            }
            refresh(cx);
        });
    })
    .detach();
}

/// `gh` as the CLIs page's sign-in runs it. gh is not an agent, so it has no entry on that page: this is the person's
/// own gh (their home, no extra environment).
fn gh_cli() -> Option<super::clis::Cli> {
    Some(super::clis::Cli {
        kind: "gh".into(),
        name: "gh".into(),
        path: Some(program("gh")?),
        version: None,
        sign_in: super::clis::SignIn::Unknown,
        account: None,
        env: Vec::new(),
        cwd: std::env::var_os("HOME").map(Into::into),
        install: None,
    })
}

/// gh's login argv (T3 Code's order: gh's own web login over HTTPS), on `host`, github.com when none is given.
fn login_argv(host: Option<&str>) -> Vec<String> {
    let host = host.unwrap_or("github.com");
    ["auth", "login", "--hostname", host, "--web", "--git-protocol", "https"].map(String::from).to_vec()
}

/// gh's logout argv for one login on one host.
fn logout_argv(host: &str, user: &str) -> Vec<String> {
    ["auth", "logout", "--hostname", host, "--user", user].map(String::from).to_vec()
}

/// Sign out: gh forgets `user`'s login on `host` (`gh auth logout`), then a rescan. gh holds the token; Nova never does.
fn sign_out(host: String, user: String, cx: &mut App) {
    if nova_data::api(cx).is_none() {
        return;
    }
    let task = cx.background_executor().spawn(async move {
        let p = program("gh").ok_or("gh is not installed".to_string())?;
        let out = std::process::Command::new(p).args(logout_argv(&host, &user)).output().map_err(|e| e.to_string())?;
        match out.status.success() {
            true => Ok(()),
            false => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        }
    });
    cx.spawn(async move |cx| {
        let r = task.await;
        cx.update(|cx| {
            if let Err(e) = r {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not sign out").detail(e), cx);
            }
            refresh(cx);
        });
    })
    .detach();
}

/// Sign out on the account gh is using on that host.
fn sign_out_button(h: &HostAccounts, acc: &str) -> Div {
    let (host, user) = (h.host.clone(), acc.to_string());
    button(format!("github-{}-{acc}-sign-out", h.host), "Sign out", move |cx| sign_out(host.clone(), user.clone(), cx))
}

/// gh's own sign-in where the person can see it (the CLIs page's terminal window), then a rescan once it closes.
/// Nova never sees the token: gh keeps it.
fn gh_sign_in(host: Option<String>, cx: &mut App) {
    if nova_data::api(cx).is_none() {
        return; // The scenes have no person's gh to sign in.
    }
    let Some(cli) = gh_cli() else {
        return nova_kit::overlays::toast(nova_kit::overlays::Toast::error("gh is not installed"), cx);
    };
    let task = cx.background_executor().spawn(async move {
        let argv = login_argv(host.as_deref());
        let args: Vec<&str> = argv.iter().map(String::as_str).collect();
        super::clis::sign_in_args(&cli, &args)
    });
    cx.spawn(async move |cx| {
        let r = task.await;
        cx.update(|cx| {
            if let Err(e) = r {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("The sign-in did not finish").detail(e), cx);
            }
            refresh(cx);
        });
    })
    .detach();
}

/// Signs gh in on its default host.
fn sign_in(cx: &mut App) {
    gh_sign_in(None, cx);
}

/// The scenes' GitHub sign-in (the app's is in the credential store), which Profile shows.
pub(crate) fn sample_signed_in(cx: &mut App) -> bool {
    cx.default_global::<ScGlobal>().0.sample_app
}

pub(crate) fn set_sample_signed_in(on: bool, cx: &mut App) {
    cx.default_global::<ScGlobal>().0.sample_app = on;
    cx.refresh_windows();
}

/// The sign-in under way, as Profile shows it: starting, the code GitHub waits for, and the last failure.
pub(crate) fn app_flow(cx: &mut App) -> (bool, Option<nova_data::seq_shell::github_app::Prompt>, Option<String>) {
    let a = &cx.default_global::<ScGlobal>().0.app;
    (a.starting, a.waiting.clone(), a.failed.clone())
}

/// This app's sign-in runs on the sample (no GitHub, no credential store) even with a back end: a staged scene, or a
/// test. Held per app, so one test never changes another's.
pub(crate) fn sample_flow(on: bool, cx: &mut App) {
    cx.default_global::<ScGlobal>().0.sample_flow = on;
}

/// The sign-in runs on the sample: with no back end, and where `sample_flow` asked for it.
pub(crate) fn sampled(cx: &App) -> bool {
    nova_data::api(cx).is_none() || cx.try_global::<ScGlobal>().is_some_and(|g| g.0.sample_flow)
}

/// GitHub answered the code: signed in (and, from the first run, peer chats on so the account links this computer),
/// or why not. A cancel says nothing.
pub(crate) fn app_finish(done: Result<(), String>, cx: &mut App) {
    let sample = sampled(cx);
    let link = {
        let g = &mut cx.default_global::<ScGlobal>().0;
        g.app.waiting = None;
        g.app.cancel = None;
        match &done {
            Ok(()) if sample => g.sample_app = true,
            Err(e) if e != nova_data::seq_shell::github_app::CANCELLED => g.app.failed = Some(e.clone()),
            _ => {}
        }
        std::mem::take(&mut g.app.link)
    };
    if done.is_ok() && link && nova_data::api(cx).is_some() {
        if let Err(e) = nova_data::accept_peers(cx) {
            nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Your computers did not link").detail(e), cx);
        }
    }
    super::account::github_changed(cx);
    refresh(cx);
    cx.refresh_windows();
}

/// The first run's Sign in with GitHub: [`app_start`], and once GitHub says yes, peer chats on.
pub(crate) fn app_start_linking(cx: &mut App) {
    cx.default_global::<ScGlobal>().0.app.link = true;
    app_start(cx);
}

/// Whether the Nova GitHub App is signed in: the scan's in the app, the sample's in the scenes.
fn app_signed_in(scanned: bool, cx: &mut App) -> bool {
    if nova_data::api(cx).is_some() {
        scanned
    } else {
        cx.default_global::<ScGlobal>().0.sample_app
    }
}

/// "Sign in with GitHub": asks GitHub for a code, shows it, then waits for the approval off the UI thread (T3 Code's
/// device flow). The scenes show a sample code and never reach GitHub or the credential store.
pub(crate) fn app_start(cx: &mut App) {
    let g = &mut cx.default_global::<ScGlobal>().0.app;
    if g.starting || g.waiting.is_some() {
        return;
    }
    g.failed = None;
    if sampled(cx) {
        cx.global_mut::<ScGlobal>().0.app.waiting = Some(sample_prompt());
        return cx.refresh_windows();
    }
    cx.global_mut::<ScGlobal>().0.app.starting = true;
    cx.refresh_windows();
    let task = cx.background_executor().spawn(async move { nova_data::seq_shell::github_app::here::start() });
    cx.spawn(async move |cx| {
        let started = task.await;
        cx.update(|cx| {
            let g = &mut cx.global_mut::<ScGlobal>().0.app;
            g.starting = false;
            match started {
                Err(e) => g.failed = Some(e),
                Ok(p) => {
                    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                    g.waiting = Some(p.clone());
                    g.cancel = Some(cancel.clone());
                    let wait = cx.background_executor().spawn(async move { nova_data::seq_shell::github_app::here::wait(&p, &cancel) });
                    cx.spawn(async move |cx| {
                        let done = wait.await;
                        cx.update(|cx| app_finish(done, cx));
                    })
                    .detach();
                }
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

fn sample_prompt() -> nova_data::seq_shell::github_app::Prompt {
    nova_data::seq_shell::github_app::Prompt::sample("WDJB-MJHT", 15 * 60_000)
}

/// Cancel: stops the wait; nothing is kept.
pub(crate) fn app_cancel(cx: &mut App) {
    let g = &mut cx.default_global::<ScGlobal>().0.app;
    g.link = false;
    if let Some(c) = g.cancel.take() {
        c.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    g.waiting = None;
    cx.refresh_windows();
}

/// Sign out: deletes the session from the credential store.
pub(crate) fn app_sign_out(cx: &mut App) {
    if sampled(cx) {
        return set_sample_signed_in(false, cx);
    }
    let task = cx.background_executor().spawn(async move { nova_data::seq_shell::github_app::here::sign_out() });
    cx.spawn(async move |cx| {
        let r = task.await;
        cx.update(|cx| {
            if let Err(e) = r {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not sign out").detail(e), cx);
            }
            super::account::github_changed(cx);
            refresh(cx);
        });
    })
    .detach();
}

/// Copies the code and opens GitHub's device page.
pub(crate) fn app_open(p: &nova_data::seq_shell::github_app::Prompt, cx: &mut App) {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(p.user_code.clone()));
    if nova_data::api(cx).is_some() {
        cx.open_url(&p.verification_uri);
    }
}

/// "Nova GitHub App": signed in, what it reaches with Install and Manage; signed out, the way to Profile, the one place
/// the GitHub sign-in and its Sign out show (Max: "can we just simply sign in, have a profile").
fn app_section(scanned: bool, cx: &mut App) -> Div {
    let t = open_section("Nova GitHub App", None, cx);
    if !app_signed_in(scanned, cx) {
        return t.child(div().debug_selector(|| "sc-app-profile".into()).child(row("sc-app", "Sign in with GitHub on Profile").flush().chevron().on_click(super::go("account"))));
    }
    let manage = div().debug_selector(|| "sc-app-manage".into()).child(
        Button::quiet_text("sc-app-manage-btn", "Manage on GitHub").on_click(|_, _, cx| cx.open_url(nova_data::seq_shell::github_app::MANAGE_URL)),
    );
    let install = div().debug_selector(|| "sc-app-install".into()).child(
        Button::quiet_text("sc-app-install-btn", "Install on an organisation").on_click(|_, _, cx| cx.open_url(nova_data::seq_shell::github_app::INSTALL_URL)),
    );
    t.child(row("sc-app-reach", "Reaches repositories in accounts and organisations that installed the app").flush().right(install).right(manage))
}

/// The hosts added with "+ Add host": the settings' in the app, the sample's in the scenes.
fn extra_hosts(cx: &mut App) -> Vec<String> {
    match nova_data::api(cx) {
        Some(api) => nova_data::sequence_core::settings::extra_hosts(&api.store.lock().unwrap()),
        None => cx.default_global::<ScGlobal>().0.sample_extra.clone(),
    }
}

/// Saves the whole added-hosts list (small, replaced, never merged); `false` when the core refused it.
fn save_extra(hosts: Vec<String>, cx: &mut App) -> bool {
    match nova_data::api(cx) {
        Some(api) => {
            let patch = serde_json::json!({ "patch": { "source_control_extra_hosts": hosts } });
            if let Err(e) = super::real::settings(&api, "app_settings_set", patch) {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not save the host").detail(e), cx);
                return false;
            }
        }
        None => cx.global_mut::<ScGlobal>().0.sample_extra = hosts,
    }
    cx.refresh_windows();
    true
}

/// "+ Add host": opens the host field, focused. Enter adds, Escape closes.
fn add_host_open(window: &mut Window, cx: &mut App) {
    if cx.default_global::<ScGlobal>().0.host_field.is_none() {
        let f = cx.new(|cx| {
            let mut f = nova_kit::controls::TextField::new("ghe.example.com", nova_kit::Role::BODY, cx);
            f.on_submit(|t, _, cx| add_host(t.to_string(), cx));
            f.on_cancel(|_, cx| {
                cx.global_mut::<ScGlobal>().0.host_field = None;
                cx.refresh_windows();
            });
            f
        });
        cx.global_mut::<ScGlobal>().0.host_field = Some(f);
    }
    let f = cx.default_global::<ScGlobal>().0.host_field.clone().expect("set above");
    window.focus(&f.focus_handle(cx), cx);
    cx.refresh_windows();
}

/// Saves `host` to the list, closes the field, then signs gh in on it (`gh auth login --hostname <host>`).
fn add_host(host: String, cx: &mut App) {
    let host = host.trim().to_lowercase();
    if host.is_empty() {
        return;
    }
    let mut hosts = extra_hosts(cx);
    if !hosts.contains(&host) {
        hosts.push(host.clone());
        if !save_extra(hosts, cx) {
            return;
        }
    }
    cx.global_mut::<ScGlobal>().0.host_field = None;
    gh_sign_in(Some(host), cx);
    cx.refresh_windows();
}

/// Remove: drops the host from the list only. gh's own sign-in for it stays (no `gh auth logout`).
fn remove_host(host: String, cx: &mut App) {
    let mut hosts = extra_hosts(cx);
    hosts.retain(|h| *h != host);
    save_extra(hosts, cx);
}

/// An added host gh has no login for yet: Sign in runs gh's login on it, Remove drops it.
fn added_host_section(host: &str, cx: &mut App) -> Div {
    let (h1, h2) = (host.to_string(), host.to_string());
    let actions = div()
        .flex()
        .items_center()
        .gap(nova_kit::u(nova_kit::units::sp_5))
        .child(button(format!("sc-{host}-sign-in"), "Sign in", move |cx| gh_sign_in(Some(h1.clone()), cx)))
        .child(button(format!("sc-{host}-remove"), "Remove", move |cx| remove_host(h2.clone(), cx)));
    open_section(host.to_string(), None, cx).child(
        row(ElementId::Name(format!("sc-{host}-added").into()), "Not signed in")
            .flush()
            .sub("Sign in with gh to use this host")
            .right(actions),
    )
}

/// The hosts switched off: the settings' in the app, the sample's in the scenes.
fn hosts_off(cx: &mut App) -> Vec<String> {
    match nova_data::api(cx) {
        Some(api) => nova_data::sequence_core::settings::hosts_off(&api.store.lock().unwrap()),
        None => cx.default_global::<ScGlobal>().0.sample_off.clone(),
    }
}

/// Turns GitHub on or off for `host`: off is saved as `false`, on removes the entry (a host with none is on).
fn set_host(host: String, on: bool, cx: &mut App) {
    match nova_data::api(cx) {
        Some(api) => {
            let val = if on { serde_json::Value::Null } else { serde_json::Value::Bool(false) };
            let patch = serde_json::json!({ "patch": { "source_control_hosts": { host: val } } });
            if let Err(e) = super::real::settings(&api, "app_settings_set", patch) {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not save").detail(e), cx);
            }
        }
        None => {
            let off = &mut cx.global_mut::<ScGlobal>().0.sample_off;
            off.retain(|h| h != &host);
            if !on {
                off.push(host);
            }
        }
    }
    cx.refresh_windows();
}

/// Whether new worktrees start from origin: the settings' in the app, the sample's in the scenes.
fn from_origin_now(cx: &mut App) -> bool {
    match nova_data::api(cx) {
        Some(api) => nova_data::sequence_core::settings::worktrees_from_origin(&api.store.lock().unwrap(), None),
        None => cx.default_global::<ScGlobal>().0.sample_from_origin,
    }
}

fn set_from_origin(on: bool, cx: &mut App) {
    match nova_data::api(cx) {
        Some(api) => {
            let patch = serde_json::json!({ "patch": { "worktrees_from_origin": on } });
            if let Err(e) = super::real::settings(&api, "app_settings_set", patch) {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not save").detail(e), cx);
            }
        }
        None => cx.global_mut::<ScGlobal>().0.sample_from_origin = on,
    }
    cx.refresh_windows();
}

/// What a new worktree's branch starts with: the settings' in the app, the sample's in the scenes.
fn prefix_now(cx: &mut App) -> String {
    match nova_data::api(cx) {
        Some(api) => nova_data::sequence_core::settings::branch_prefix(&api.store.lock().unwrap(), None),
        None => cx.default_global::<ScGlobal>().0.sample_prefix.clone(),
    }
}

/// Saves the branch prefix ("t3" saves as "t3/"); a name git cannot take is refused with a toast and nothing changes.
fn set_prefix(text: &str, cx: &mut App) {
    use nova_data::sequence_core::worktree::{branch_prefix, valid_prefix};
    if !valid_prefix(text) {
        let why = "Use letters, digits, -, _, . and /, starting with a letter or digit, such as max/.";
        nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Not a branch prefix").detail(why), cx);
        return;
    }
    let prefix = branch_prefix(text);
    match nova_data::api(cx) {
        Some(api) => {
            let patch = serde_json::json!({ "patch": { "worktree_branch_prefix": prefix } });
            if let Err(e) = super::real::settings(&api, "app_settings_set", patch) {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not save").detail(e), cx);
            }
        }
        None => cx.global_mut::<ScGlobal>().0.sample_prefix = prefix,
    }
    cx.refresh_windows();
}

/// The prefix field, kept so typing survives a re-draw. Enter saves.
fn prefix_field(preset: &str, cx: &mut App) -> gpui::Entity<nova_kit::controls::TextField> {
    if let Some(f) = cx.default_global::<ScGlobal>().0.prefix_field.clone() {
        return f;
    }
    let field = cx.new(|cx| {
        let mut f = nova_kit::controls::TextField::new("seq/", nova_kit::Role::BODY, cx).with_text(preset.to_string());
        f.on_submit(|t, _, cx| set_prefix(t, cx));
        f
    });
    cx.global_mut::<ScGlobal>().0.prefix_field = Some(field.clone());
    field
}

/// "Worktrees" (T3 Code's `WorktreesSettings` and `BranchNamingSettings`' prefix): New worktrees start from origin,
/// and what a new worktree's branch is called.
fn worktrees_section(cx: &mut App) -> Div {
    let on = from_origin_now(cx);
    let toggle = div()
        .debug_selector(|| "sc-from-origin-switch".into())
        .child(Toggle::new(ElementId::Name("sc-from-origin-toggle".into()), on).on_change(|on, _, cx| set_from_origin(on, cx)));
    let prefix = prefix_now(cx);
    let field = prefix_field(&prefix, cx);
    open_section("Worktrees", None, cx)
        .child(
            row("sc-from-origin", "New worktrees start from origin")
                .flush()
                // Walk r6 (two sentences about remote branches); the coordinator's line.
                .sub("Starts from the latest on GitHub.")
                .right(toggle),
        )
        .child(
            row("sc-branch-prefix", "Branch prefix")
                .flush()
                // Walk r6 (601h: the line was cut at the default window); the coordinator's line.
                .sub(format!("Branches start as {prefix}42."))
                .right(nova_kit::controls::pill_host(&field, Some(nova_kit::units::SETTING_CONTROL_W), false, cx)),
        )
}

/// "Commits & pull requests": each `commit_writing` mode, its label and its line (T3 Code's `MODE_OPTIONS`, plus Off).
const MODES: [(&str, &str, &str); 4] = [
    ("off", "Off", "Ship uses the chat's title as the commit message and fills the pull request from the commits."),
    ("repository", "Repository conventions", "Commit messages and pull request titles and descriptions match each project's history."),
    ("conventional", "Conventional Commits", "Conventional Commit prefixes, with short pull request titles and descriptions."),
    ("custom", "Custom instructions", "Your instructions shape commit messages and pull request titles and descriptions."),
];

/// The writing mode (`commit_writing`) and the custom instructions.
fn writing_now(cx: &mut App) -> (String, String) {
    match nova_data::api(cx) {
        Some(api) => {
            let v = api.store.lock().unwrap().app_settings(None).map(|a| a.values).unwrap_or_default();
            (v["commit_writing"].as_str().unwrap_or("off").to_string(), v["writing_instructions"].as_str().unwrap_or("").to_string())
        }
        None => {
            let g = &cx.default_global::<ScGlobal>().0;
            (g.sample_mode.clone(), g.sample_text.clone())
        }
    }
}

/// Saves `commit_writing` and/or `writing_instructions` (an empty instruction is saved as none).
fn set_writing(mode: Option<&str>, text: Option<String>, cx: &mut App) {
    match nova_data::api(cx) {
        Some(api) => {
            let mut patch = serde_json::Map::new();
            if let Some(m) = mode {
                patch.insert("commit_writing".into(), m.into());
            }
            if let Some(t) = &text {
                let t = t.trim();
                patch.insert("writing_instructions".into(), if t.is_empty() { serde_json::Value::Null } else { t.into() });
            }
            if let Err(e) = super::real::settings(&api, "app_settings_set", serde_json::json!({ "patch": patch })) {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not save").detail(e), cx);
            }
        }
        None => {
            let g = &mut cx.global_mut::<ScGlobal>().0;
            if let Some(m) = mode {
                g.sample_mode = m.to_string();
            }
            if let Some(t) = text {
                g.sample_text = t;
            }
        }
    }
    cx.refresh_windows();
}

/// The instructions field, kept so typing survives a re-draw. Enter saves.
fn writing_field(preset: &str, cx: &mut App) -> gpui::Entity<nova_kit::controls::TextField> {
    if let Some(f) = cx.default_global::<ScGlobal>().0.field.clone() {
        return f;
    }
    let field = cx.new(|cx| {
        let mut f = nova_kit::controls::TextField::new("Keep commit subjects under 60 characters.", nova_kit::Role::BODY, cx).with_text(preset.to_string());
        f.on_submit(|t, _, cx| set_writing(None, Some(t.to_string()), cx));
        f
    });
    cx.global_mut::<ScGlobal>().0.field = Some(field.clone());
    field
}

/// Settings, Source control, "Commits & pull requests" (T3 Code's `SourceControlWritingSettings`): how a model writes
/// Ship's commit message and pull request, and, for Custom instructions, the instructions. Nova's one writer is the
/// cheap model that names chats.
fn writing_section(cx: &mut App) -> Div {
    let (mode, text) = writing_now(cx);
    let (_, label, line) = MODES.iter().find(|m| m.0 == mode).copied().unwrap_or(MODES[0]);
    let pick = choice_of("sc-write-mode", label, MODES.iter().map(|m| SharedString::from(m.1)).collect())
        .on_pick(|v, _, cx| {
            if let Some(m) = MODES.iter().find(|m| m.1 == v.as_ref()) {
                set_writing(Some(m.0), None, cx);
            }
        });
    let mut t = open_section("Commits & pull requests", None, cx).child(row("sc-write", "Writing").flush().sub(line).right(pick));
    if mode == "custom" {
        let field = writing_field(&text, cx);
        t = t.child(
            row("sc-instructions", "Instructions")
                .flush()
                .sub("Press Enter to save.")
                .right(nova_kit::controls::pill_host(&field, Some(nova_kit::units::SETTING_CONTROL_W), false, cx)),
        );
    }
    t
}

/// A tool's mark at the head of its row (T3 Code's `SourceControlItemMark`).
fn mark(name: &str, cx: &App) -> gpui::AnyElement {
    match name {
        "github" => super::ui::brand("github", 16., cx),
        _ => nova_kit::icons::icon("git-branch", 16., cx.theme().text1).into_any_element(),
    }
}

/// A tool's version beside its name, in the code font (T3 Code's `<code>`).
fn version(v: &str, cx: &App) -> Div {
    div().ml(nova_kit::u(nova_kit::units::sp_3)).child(nova_kit::typeface::label(v.to_string(), nova_kit::typeface::Role::MONO_META, cx.theme().text3))
}

fn button(id: String, text: &'static str, f: impl Fn(&mut App) + 'static) -> Div {
    let sel = id.clone();
    div().debug_selector(move || sel).child(Button::quiet_text(ElementId::Name(id.into()), text).on_click(move |_, _, cx| f(cx)))
}

/// A login as the page shows it: the name when revealed, else "Account N" (T3 Code redacts logins by default).
fn login(acc: &str, n: usize, revealed: bool) -> String {
    if revealed {
        acc.to_string()
    } else {
        format!("Account {n}")
    }
}

/// The GitHub row's one-line summary, T3 Code's `itemSummary` in Nova's words.
fn summary(scan: &Scan, off: &[String], revealed: bool) -> String {
    if scan.gh.is_none() {
        return "Not available on this computer: install gh from cli.github.com".into();
    }
    let accounts = match &scan.accounts {
        Ok(a) => a,
        Err(e) => return format!("Could not verify GitHub. {e}"),
    };
    let hosts = group_gh_accounts(accounts);
    let signed_in: Vec<&HostAccounts> = hosts.iter().filter(|h| !h.selectable.is_empty()).collect();
    if signed_in.is_empty() {
        return "GitHub is not signed in on this computer. Sign in with gh to open pull requests.".into();
    }
    let on: Vec<&&HostAccounts> = signed_in.iter().filter(|h| !is_off(off, &h.host)).collect();
    let Some(first) = on.first() else {
        return "Every GitHub host is turned off.".into();
    };
    match &first.active {
        Some(a) if revealed => format!("Authenticated as {a}"),
        _ => "Authenticated".into(),
    }
}

fn is_off(off: &[String], host: &str) -> bool {
    off.iter().any(|h| h.eq_ignore_ascii_case(host))
}

/// One host's block: its on/off switch in the head, then its accounts.
fn host_section(h: &HostAccounts, on: bool, revealed: bool, cx: &mut App) -> Div {
    let host = h.host.clone();
    let toggle = div()
        .debug_selector({
            let s = format!("sc-{}-on", h.host);
            move || s
        })
        .child(Toggle::new(ElementId::Name(format!("sc-{}-toggle", h.host).into()), on).on_change(move |on, _, cx| set_host(host.clone(), on, cx)));
    let mut t = open_section(h.host.clone(), Some(toggle.into_any_element()), cx);
    let id = |acc: &str| format!("github-{}-{acc}", h.host);
    if !on {
        return t.child(row(ElementId::Name(format!("sc-{}-off", h.host).into()), "Turned off").flush().sub("Nova runs no gh for repositories on this host"));
    }
    if let [only] = h.selectable.as_slice() {
        let r = row(ElementId::Name(id(only).into()), format!("Signed in as {}", login(only, 1, revealed))).flush();
        t = t.child(if h.active.is_some() { r.right(sign_out_button(h, only)) } else { r.right(switch_button(h, only)) });
    } else {
        for (n, acc) in h.selectable.iter().enumerate() {
            // T3 Code: one clear active account; every other signed-in one offers Switch and says nothing else.
            let mut r = row(ElementId::Name(id(acc).into()), login(acc, n + 1, revealed)).flush();
            r = if h.active.as_deref() == Some(acc.as_str()) { r.sub("Active account").right(sign_out_button(h, acc)) } else { r.right(switch_button(h, acc)) };
            t = t.child(r);
        }
    }
    let n0 = h.selectable.len();
    if let Some(stale) = &h.stale_active {
        let k = n0 + 1 + h.broken.iter().position(|b| b == stale).unwrap_or(0);
        t = t.child(warn(format!("sc-{}-stale", h.host), format!("gh's active login, {}, is no longer signed in, so gh fails until you switch.", login(stale, k, revealed)), cx));
    }
    for (k, acc) in h.broken.iter().enumerate() {
        let shown = login(acc, n0 + k + 1, revealed);
        t = t.child(row(ElementId::Name(id(acc).into()), shown).flush().sub("Can't be used: gh reports this login as invalid").right({
            let host = h.host.clone();
            button(format!("{}-sign-in", id(acc)), "Sign in again", move |cx| gh_sign_in(Some(host.clone()), cx))
        }));
    }
    if h.selectable.len() > 1 {
        t = t.child(note(format!("sc-{}-machine", h.host), "Switching changes gh for this whole computer", cx));
    }
    // The variable gh takes this host's token from: what `gh auth status` said, else the one the environment sets
    // (T3 Code's `environmentToken`; a name only, never a value, and never read in the scenes).
    let env_var = h.env_var.clone().or_else(|| {
        nova_data::api(cx)
            .is_some()
            .then(|| nova_data::sequence_core::ghenv::env_token_var(&h.host, &|k| std::env::var(k).ok()).map(String::from))
            .flatten()
    });
    if let Some(var) = &env_var {
        t = t.child(warn(format!("sc-{}-env", h.host), format!("{var} is set in the environment, so it overrides the account chosen here until it is unset."), cx));
    }
    t
}

fn switch_button(h: &HostAccounts, acc: &str) -> Div {
    let (host, user) = (h.host.clone(), acc.to_string());
    button(format!("github-{}-{acc}-switch", h.host), "Switch", move |cx| switch(host.clone(), user.clone(), cx))
}

/// A quiet line under a host's rows.
fn note(id: String, text: impl Into<SharedString>, cx: &App) -> Div {
    let sel = id.clone();
    div().debug_selector(move || sel).py(nova_kit::u(nova_kit::units::sp_5)).child(meta(text, cx))
}

/// A caution under a host's rows, in the warning ink (T3 Code's `text-warning`).
fn warn(id: String, text: impl Into<SharedString>, cx: &App) -> Div {
    let t = cx.theme();
    let sel = id.clone();
    div().debug_selector(move || sel).py(nova_kit::u(nova_kit::units::sp_5)).child(nova_kit::typeface::label(text, nova_kit::typeface::Role::META, t.warn))
}

/// The page at a sub-path: the scenes' `details` opens GitHub's details (scene 601j), once.
pub fn page_at(arg: &str, window: &mut Window, cx: &mut App) -> Div {
    if arg == "details" && nova_data::api(cx).is_none() && !cx.default_global::<ScGlobal>().0.open {
        cx.global_mut::<ScGlobal>().0.open = true;
    }
    page(window, cx)
}

pub fn page(window: &mut Window, cx: &mut App) -> Div {
    let real = nova_data::api(cx).is_some();
    if real && cx.default_global::<ScGlobal>().0.scan.is_none() {
        refresh(cx);
    }
    let (scan, scanning, open, revealed) = {
        let g = &cx.default_global::<ScGlobal>().0;
        (if real { g.scan.clone() } else { Some(sample_scan()) }, g.scanning, g.open, g.revealed)
    };
    let col = column("Source control", None, cx);
    let _ = scanning;
    let rescan = div().debug_selector(|| "sc-rescan".into()).child(Button::icon_only("sc-rescan-btn", "refresh").on_click(|_, _, cx| refresh(cx)));
    const VCS: &str = "Version control on this computer";

    let Some(scan) = scan else {
        let t = open_section(VCS, Some(rescan.into_any_element()), cx)
            .child(row("sc-git", "Git").flush().sub("Checking"))
            .child(row("sc-gh", "GitHub").flush().sub("Checking"));
        return col.child(lead(t));
    };
    if scan.git.is_none() && scan.gh.is_none() {
        let t = open_section("This computer", None, cx).child(
            row("sc-none", "Git not found")
                .flush()
                .sub("Install Git, and gh if you use GitHub, then rescan.")
                .right(button("sc-scan".into(), "Scan", refresh)),
        );
        return col.child(lead(t));
    }

    let mut git = row("sc-git", "Git").flush().lead(mark("git", cx), ROW_PAD, ROW_PAD + 26.).sub(match &scan.git {
        Some(_) => "Available",
        None => "Not available on this computer: install Git from git-scm.com",
    });
    if let Some(Some(v)) = &scan.git {
        git = git.after(version(&format!("git version {v}"), cx));
    }
    let vcs = open_section(VCS, Some(rescan.into_any_element()), cx).child(git);

    let off = hosts_off(cx);
    let chevron = div()
        .debug_selector(|| "sc-github-details".into())
        .child(Button::icon_only("sc-github-details-btn", if open { "chevron-up" } else { "chevron-down" }).on_click(|_, _, cx| {
            let g = &mut cx.global_mut::<ScGlobal>().0;
            g.open = !g.open;
            cx.refresh_windows();
        }));
    let mut gh_row = row("sc-github", "GitHub").flush().lead(mark("github", cx), ROW_PAD, ROW_PAD + 26.).sub(summary(&scan, &off, revealed));
    if let Some(Some(v)) = &scan.gh {
        gh_row = gh_row.after(version(&format!("gh version {v}"), cx));
    }
    let hosts = scan.accounts.as_ref().map(|a| group_gh_accounts(a)).unwrap_or_default();
    let any_account = hosts.iter().any(|h| !h.selectable.is_empty() || !h.broken.is_empty());
    if scan.gh.is_some() {
        gh_row = if any_account { gh_row.right(chevron) } else { gh_row.right(button("github-sign-in".into(), "Sign in", sign_in)) };
    }
    let providers = open_section("Source control providers", None, cx).child(gh_row);

    let writing = div()
        .child(div().mt(nova_kit::u(SECTION_GAP)).child(worktrees_section(cx)))
        .child(div().mt(nova_kit::u(SECTION_GAP)).child(writing_section(cx)));
    let mut col = col.child(lead(vcs)).child(div().mt(nova_kit::u(SECTION_GAP)).child(providers));
    if !(open && any_account) {
        if scan.gh.is_some() && !any_account {
            col = col.child(note("sc-login-hint".into(), "Sign in with gh auth login on this computer, then rescan to choose accounts here.", cx));
        }
        return col.child(writing);
    }
    let reveal = button("sc-reveal".into(), if revealed { "Hide accounts" } else { "Show accounts" }, |cx| {
        let g = &mut cx.global_mut::<ScGlobal>().0;
        g.revealed = !g.revealed;
        cx.refresh_windows();
    });
    let intro = div()
        .mt(nova_kit::u(SECTION_GAP))
        .flex()
        .items_center()
        .justify_between()
        .gap(nova_kit::u(12.))
        .child(meta("Choose which gh login each GitHub host uses, or turn a host off.", cx))
        .child(reveal);
    col = col.child(intro);
    col = col.child(div().mt(nova_kit::u(SECTION_GAP)).child(app_section(scan.app, cx)));
    for h in &hosts {
        let on = !is_off(&off, &h.host);
        col = col.child(div().mt(nova_kit::u(SECTION_GAP)).child(host_section(h, on, revealed, cx)));
    }
    for extra in extra_hosts(cx).into_iter().filter(|e| !hosts.iter().any(|h| h.host.eq_ignore_ascii_case(e))) {
        col = col.child(div().mt(nova_kit::u(SECTION_GAP)).child(added_host_section(&extra, cx)));
    }
    if let Some(f) = cx.default_global::<ScGlobal>().0.host_field.clone() {
        let input = div()
            .debug_selector(|| "sc-add-host-field".into())
            .child(nova_kit::controls::pill_host(&f, Some(nova_kit::units::SETTING_CONTROL_W), false, cx));
        col = col.child(div().mt(nova_kit::u(SECTION_GAP)).child(row("sc-add-host", "Host").flush().sub("Press Enter to add and sign in with gh.").right(input)));
    }
    col = col.child(div().mt(nova_kit::u(nova_kit::units::sp_5)).child(super::ui::add_row("sc-add", "Add host", |_, w, cx| add_host_open(w, cx), window, cx)));
    col.child(writing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(cx: &mut gpui::TestAppContext) -> &mut gpui::VisualTestContext {
        cx.update(nova_kit::theme::init);
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("github".into()), nova_shell::Chrome::Mac));
        cx.run_until_parked();
        assert!(cx.debug_bounds("sc-github.com-on").is_none(), "details start closed, as in T3 Code");
        cx.update(|_, cx| cx.default_global::<ScGlobal>().0.open = true);
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        cx
    }

    /// The scenes' accounts: github.com draws the active one with Sign out, the other with Switch, the failed one
    /// with Sign in again, and the whole-computer line; the switched-off host draws only "Turned off".
    #[gpui::test]
    fn the_page_offers_switch_sign_in_again_and_a_host_switch(cx: &mut gpui::TestAppContext) {
        let cx = open(cx);
        assert!(cx.debug_bounds("github-github.com-jordan-lee-switch").is_some(), "switch to the other account");
        assert!(cx.debug_bounds("github-github.com-jordan-work-switch").is_none(), "the active one has no Switch");
        assert!(cx.debug_bounds("github-github.com-jordan-work-sign-out").is_some(), "the active one offers Sign out");
        assert!(cx.debug_bounds("github-github.com-jordan-old-sign-in").is_some(), "a failed sign-in offers Sign in again");
        assert!(cx.debug_bounds("sc-github.com-machine").is_some(), "switching is machine-wide, and the page says so");
        assert!(cx.debug_bounds("sc-github.com-on").is_some() && cx.debug_bounds("sc-ghe.example.com-on").is_some(), "every host has its switch");
        assert!(cx.debug_bounds("sc-ghe.example.com-off").is_some(), "a host that is off says so");
        assert!(cx.debug_bounds("github-ghe.example.com-jlee").is_none(), "and lists no accounts");
        assert!(cx.debug_bounds("sc-rescan").is_some() && cx.debug_bounds("sc-git").is_some() && cx.debug_bounds("sc-github").is_some());
    }

    /// Turning a host on and off moves its block between its accounts and "Turned off"; Details closes the block.
    #[gpui::test]
    fn the_host_switch_and_details_change_what_is_drawn(cx: &mut gpui::TestAppContext) {
        let cx = open(cx);
        cx.update(|_, cx| set_host("ghe.example.com".into(), true, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("github-ghe.example.com-jlee").is_some(), "on: its account is listed");
        assert!(cx.debug_bounds("sc-ghe.example.com-off").is_none());
        cx.update(|_, cx| set_host("github.com".into(), false, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("sc-github.com-off").is_some());
        assert!(cx.debug_bounds("github-github.com-jordan-lee-switch").is_none(), "off: no Switch for it");
        cx.update(|_, cx| cx.global_mut::<ScGlobal>().0.open = false);
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        assert!(cx.debug_bounds("sc-ghe.example.com-on").is_none(), "closed details hide the account block");
        assert!(cx.debug_bounds("sc-github-details").is_some());
    }

    /// The Branch prefix row shows the prefix in force; Enter's text is saved with its `/`, and a name git cannot take
    /// is refused and leaves it as it was.
    #[gpui::test]
    fn the_branch_prefix_row_saves_ref_safe_names_only(cx: &mut gpui::TestAppContext) {
        let cx = open(cx);
        assert!(cx.debug_bounds("sc-branch-prefix").is_some(), "Worktrees has the Branch prefix row");
        assert_eq!(cx.update(|_, cx| prefix_now(cx)), "seq/");
        cx.update(|_, cx| set_prefix("max", cx));
        assert_eq!(cx.update(|_, cx| prefix_now(cx)), "max/", "a missing / is added");
        cx.update(|_, cx| set_prefix("a..b", cx));
        assert_eq!(cx.update(|_, cx| prefix_now(cx)), "max/", "a refused name changes nothing");
    }

    /// The writing switch shows the instructions only when on, and saves both (the scenes keep them in memory).
    #[gpui::test]
    fn the_writing_mode_shows_instructions_only_for_custom(cx: &mut gpui::TestAppContext) {
        let cx = open(cx);
        assert!(cx.debug_bounds("sc-write").is_some() && cx.debug_bounds("sc-instructions").is_some(), "custom: the instructions row");
        cx.update(|_, cx| set_writing(Some("conventional"), None, cx));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        assert!(cx.debug_bounds("sc-instructions").is_none(), "another mode: no instructions row");
        cx.update(|_, cx| set_writing(Some("custom"), Some("Keep it short.".into()), cx));
        assert_eq!(cx.update(|_, cx| writing_now(cx)), ("custom".to_string(), "Keep it short.".to_string()), "the scenes store what was picked and typed");
        assert!(MODES.iter().map(|m| m.0).eq(nova_data::sequence_core::writing::MODES), "the page offers exactly core's modes, in order");
    }

    /// An added host gh does not know shows Sign in and Remove; "+ Add host" opens the field and Enter's text joins the
    /// list; Remove drops it. gh's login line takes the host.
    #[gpui::test]
    fn an_added_host_can_be_signed_in_or_removed(cx: &mut gpui::TestAppContext) {
        let cx = open(cx);
        assert!(cx.debug_bounds("sc-git.corp.example-added").is_some(), "the added host, not signed in");
        assert!(cx.debug_bounds("sc-git.corp.example-sign-in").is_some() && cx.debug_bounds("sc-git.corp.example-remove").is_some());
        assert!(cx.debug_bounds("sc-add").is_some(), "+ Add host");
        cx.update(|w, cx| add_host_open(w, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("sc-add-host-field").is_some(), "the field opens");
        cx.update(|_, cx| add_host(" GHE.New.Example ".into(), cx));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        assert!(cx.debug_bounds("sc-add-host-field").is_none(), "added: the field closes");
        assert!(cx.debug_bounds("sc-ghe.new.example-added").is_some(), "lowercased and listed");
        cx.update(|_, cx| remove_host("git.corp.example".into(), cx));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        assert!(cx.debug_bounds("sc-git.corp.example-added").is_none(), "removed");
        assert_eq!(login_argv(Some("ghe.new.example")), ["auth", "login", "--hostname", "ghe.new.example", "--web", "--git-protocol", "https"]);
        assert_eq!(login_argv(None), ["auth", "login", "--hostname", "github.com", "--web", "--git-protocol", "https"]);
        assert_eq!(logout_argv("github.com", "jordan-work"), ["auth", "logout", "--hostname", "github.com", "--user", "jordan-work"]);
    }

    /// "New worktrees start from origin" draws its switch and saves it.
    #[gpui::test]
    fn the_worktrees_switch_saves(cx: &mut gpui::TestAppContext) {
        let cx = open(cx);
        assert!(cx.debug_bounds("sc-from-origin").is_some() && cx.debug_bounds("sc-from-origin-switch").is_some());
        assert!(!cx.update(|_, cx| from_origin_now(cx)), "off by default");
        cx.update(|_, cx| set_from_origin(true, cx));
        assert!(cx.update(|_, cx| from_origin_now(cx)));
    }

    /// Contract change: the Nova GitHub App's sign-in, its code and Sign out moved to Profile, the one place it shows
    /// (Max: "can we just simply sign in, have a profile, and connect everything through there"; Profile's
    /// `github_signs_in_on_profile_with_sign_out` walks its states). Signed out, this page leads there; signed in, it
    /// keeps Install and Manage and no Sign out of its own.
    #[gpui::test]
    fn the_app_signs_in_on_profile_and_keeps_install_and_manage_here(cx: &mut gpui::TestAppContext) {
        let cx = open(cx);
        assert!(cx.debug_bounds("sc-app-profile").is_some(), "signed out: the way to Profile");
        assert!(cx.debug_bounds("sc-app-sign-in").is_none() && cx.debug_bounds("sc-app-code").is_none(), "no sign-in of its own");
        cx.update(|_, cx| set_sample_signed_in(true, cx));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        assert!(cx.debug_bounds("sc-app-manage").is_some() && cx.debug_bounds("sc-app-install").is_some(), "signed in: Install, Manage");
        assert!(cx.debug_bounds("sc-app-sign-out").is_none() && cx.debug_bounds("sc-app-profile").is_none(), "Sign out is on Profile");
        cx.update(|_, cx| app_sign_out(cx));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        assert!(cx.debug_bounds("sc-app-profile").is_some(), "signed out again");
    }

    /// T3 Code's summaries and redaction: names hidden until revealed, every host off, failed and missing gh.
    #[test]
    fn summary_and_login_follow_t3() {
        let s = sample_scan();
        assert_eq!(summary(&s, &[], false), "Authenticated");
        assert_eq!(summary(&s, &[], true), "Authenticated as jordan-work");
        assert_eq!(summary(&s, &["github.com".into(), "GHE.example.com".into()], true), "Every GitHub host is turned off.");
        assert_eq!(summary(&s, &["github.com".into()], true), "Authenticated as jlee", "the first host that is on");
        let none = Scan { gh: None, ..sample_scan() };
        assert!(summary(&none, &[], true).starts_with("Not available on this computer"));
        let err = Scan { accounts: Err("gh timed out".into()), ..sample_scan() };
        assert_eq!(summary(&err, &[], true), "Could not verify GitHub. gh timed out");
        let out = Scan { accounts: Ok(vec![]), ..sample_scan() };
        assert!(summary(&out, &[], true).starts_with("GitHub is not signed in"));
        assert_eq!(login("jordan-lee", 2, false), "Account 2");
        assert_eq!(login("jordan-lee", 2, true), "jordan-lee");
    }
}
