//! Import's From GitHub card. With GitHub signed in it lists the account's repositories, and Import brings one into the
//! workspace the person is in with no token asked: cloned beside their other projects on the GitHub sign-in, linked
//! into the workspace, and noted in the workspace's memory so every Pilot working there finds it. Signed out, one Sign
//! in opens Profile's GitHub sign-in.
use gpui::prelude::FluentBuilder;
use gpui::{div, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window};
use nova_data::seq_shell::github_import::Repo;
use nova_kit::controls::{Button, ButtonKind};
use nova_kit::typeface::Role;
use nova_kit::u;
use std::collections::HashMap;

use super::ui::{brand, meta, open_section, row};

/// The repositories shown before Show all.
pub const FIRST: usize = 6;

/// Where one repository's Import is.
#[derive(Clone, Debug, PartialEq)]
pub enum Got {
    Importing,
    /// In the workspace named; empty outside every workspace (its note is then in the person's own memory).
    In(String),
    Failed(String),
}

#[derive(Default)]
struct State {
    /// The account's repositories: `Ok(None)` signed out; `None` not read yet.
    list: Option<Result<Option<Vec<Repo>>, String>>,
    reading: bool,
    got: HashMap<String, Got>,
    all: bool,
}

impl gpui::Global for State {}

/// The stand-in account's repositories (scenes and tests).
pub fn sample() -> Vec<Repo> {
    let r = |name: &str, private: bool, about: &str, lang: &str| Repo {
        full_name: name.into(),
        private,
        description: (!about.is_empty()).then(|| about.into()),
        default_branch: Some("main".into()),
        language: (!lang.is_empty()).then(|| lang.into()),
        clone_url: None,
    };
    vec![
        r("harbor-labs/site", true, "The marketing site and its blog", "TypeScript"),
        r("harbor-labs/api", true, "Public API and webhooks", "Rust"),
        r("harbor-labs/design-system", false, "Tokens, icons and components", "TypeScript"),
        r("harbor-labs/infra", true, "", "HCL"),
        r("jordan-lee/dotfiles", false, "", "Shell"),
    ]
}

/// The repositories as the card shows them: the sample's in scenes, else the sign-in's, read once off the UI thread.
fn list_now(cx: &mut App) -> Option<Result<Option<Vec<Repo>>, String>> {
    if super::github::sampled(cx) {
        return Some(Ok(super::github::sample_signed_in(cx).then(sample)));
    }
    let s = cx.default_global::<State>();
    if s.list.is_none() && !s.reading {
        s.reading = true;
        let task = cx.background_executor().spawn(async move { nova_data::peers::github_repos() });
        cx.spawn(async move |cx| {
            let got = task.await;
            cx.update(|cx| {
                let s = cx.default_global::<State>();
                (s.list, s.reading) = (Some(got), false);
                cx.refresh_windows();
            });
        })
        .detach();
    }
    cx.default_global::<State>().list.clone()
}

/// A sign-in or sign-out finished: the card reads the account again.
pub fn changed(cx: &mut App) {
    let s = cx.default_global::<State>();
    (s.list, s.reading) = (None, false);
}

/// What Import has done for `name`.
pub fn got(name: &str, cx: &mut App) -> Option<Got> {
    cx.default_global::<State>().got.get(name).cloned()
}

fn set_got(name: &str, g: Got, cx: &mut App) {
    cx.default_global::<State>().got.insert(name.to_string(), g);
    cx.refresh_windows();
}

/// The current workspace's name, for "In Harbor" (the sample's when there is no store).
fn workspace_name(cx: &App) -> Option<String> {
    let Some(api) = nova_data::api(cx) else { return Some("Harbor".into()) };
    let id = crate::pages::foundations::workspace::current_in(&api)?;
    let list = api.workspaces_list(None).ok()?;
    list.into_iter().find(|w| w.id == id || w.name == id).map(|w| w.name)
}

/// Import: clone off the UI thread on the sign-in, then link it into the current workspace and note it in that
/// workspace's memory. The sample only says where it would land.
pub fn import(repo: Repo, cx: &mut App) {
    let name = repo.full_name.clone();
    if matches!(got(&name, cx), Some(Got::Importing | Got::In(_))) {
        return;
    }
    let Some(api) = nova_data::api(cx) else {
        let at = workspace_name(cx).unwrap_or_default();
        return set_got(&name, Got::In(at), cx);
    };
    set_got(&name, Got::Importing, cx);
    let mut rows = api.projects_list().unwrap_or_default();
    nova_data::sequence_core::sort::by_key(&mut rows, |r| r.created_at);
    let paths: Vec<String> = rows.into_iter().map(|r| r.path).collect();
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(std::path::PathBuf::from);
    let parent = crate::pages::foundations::project_new::default_parent(&paths, home);
    let job = {
        let repo = repo.clone();
        cx.background_executor().spawn(async move { nova_data::peers::github_clone(&repo, &parent) })
    };
    cx.spawn(async move |cx| {
        let made = job.await;
        cx.update(|cx| {
            let done = made.and_then(|f| {
                crate::pages::foundations::project_new::keep(&api, &f.path)?;
                api.github_import_note(repo, f.path.clone())?;
                Ok(f.path)
            });
            match done {
                Ok(_) => {
                    let at = workspace_name(cx).unwrap_or_default();
                    let said = if at.is_empty() { format!("Imported {name}") } else { format!("Imported {name} into {at}") };
                    nova_kit::overlays::toast(nova_kit::overlays::Toast::done(said), cx);
                    set_got(&name, Got::In(at), cx);
                }
                Err(e) => set_got(&name, Got::Failed(e), cx),
            }
        });
    })
    .detach();
}

/// The card: signed out, GitHub with Sign in; signed in, the repositories with Import each.
pub fn card(window: &mut Window, cx: &mut App) -> Div {
    let _ = window;
    let card = open_section("From GitHub", None, cx).debug_selector(|| "import-github".into());
    let github = |cx: &mut App| row("import-github-row", "GitHub").flush().lead(brand("github", 18., cx), 15., 44.).role(Role::BODY);
    match list_now(cx) {
        None => card.child(github(cx).right(div().debug_selector(|| "import-github-checking".into()).child(meta("Checking", cx))).last(true)),
        Some(Ok(None)) => {
            let sign_in = Button::setting("import-github-sign-in-btn", "Sign in", ButtonKind::Secondary)
                .on_click(|_, w, cx| super::navigate(nova_shell::Route::SettingsPage("account".into()), w, cx));
            card.child(github(cx).sub("Sign in to bring a repository into this workspace.").right(div().debug_selector(|| "import-github-sign-in".into()).child(sign_in)).last(true))
        }
        Some(Err(e)) => card.child(github(cx).sub(e).right(meta("Not read", cx)).last(true)),
        Some(Ok(Some(list))) if list.is_empty() => card.child(github(cx).sub("This account has no repositories.").last(true)),
        Some(Ok(Some(list))) => {
            let all = cx.default_global::<State>().all;
            let shown = if all { list.len() } else { list.len().min(FIRST) };
            let more = list.len() - shown;
            let mut card = card;
            for (i, repo) in list.into_iter().take(shown).enumerate() {
                card = card.child(repo_row(repo, i + 1 == shown && more == 0, cx));
            }
            card.when(more > 0, |c| {
                let show = Button::quiet_text("import-github-more-btn", format!("Show {more} more")).on_click(|_, _, cx| {
                    cx.default_global::<State>().all = true;
                    cx.refresh_windows();
                });
                c.child(div().debug_selector(|| "import-github-more".into()).px(u(super::ui::ROW_PAD)).py(u(nova_kit::units::sp_5)).child(show))
            })
        }
    }
}

fn repo_row(repo: Repo, last: bool, cx: &mut App) -> Div {
    let name: SharedString = repo.full_name.clone().into();
    let key = name.replace('/', "-");
    let about = repo.description.clone().filter(|d| !d.trim().is_empty());
    let sub = match (repo.private, about) {
        (true, Some(d)) => format!("Private. {d}"),
        (true, None) => "Private".to_string(),
        (false, Some(d)) => d,
        (false, None) => "Public".to_string(),
    };
    let right: gpui::AnyElement = match got(&name, cx) {
        Some(Got::In(at)) => div().debug_selector(move || format!("import-github-{key}-in")).child(meta(if at.is_empty() { "Imported".to_string() } else { format!("In {at}") }, cx)).into_any_element(),
        Some(Got::Importing) => div().debug_selector(move || format!("import-github-{key}-busy")).child(Button::setting(ElementId::Name(format!("import-github-{name}-btn").into()), "Importing", ButtonKind::Secondary).disabled()).into_any_element(),
        got => {
            let failed = matches!(got, Some(Got::Failed(_)));
            let sel = format!("import-github-{key}-import");
            let b = Button::setting(ElementId::Name(format!("import-github-{name}-btn").into()), if failed { "Try again" } else { "Import" }, ButtonKind::Secondary);
            div().debug_selector(move || sel).child(b.on_click(move |_, _, cx| import(repo.clone(), cx))).into_any_element()
        }
    };
    let sub = match got(&name, cx) {
        Some(Got::Failed(e)) => e,
        _ => sub,
    };
    div().child(row(ElementId::Name(format!("import-github-repo-{name}").into()), name.clone()).flush().lead(brand("github", 18., cx), 15., 44.).role(Role::BODY).sub(sub).height(56.).right(right).last(last))
}

#[cfg(test)]
mod tests {
    fn import_page(cx: &mut gpui::TestAppContext, signed_in: bool) -> &mut gpui::VisualTestContext {
        cx.update(nova_kit::theme::init);
        let route = nova_shell::Route::SettingsPage("import".into());
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_W), gpui::px(1600.)));
        cx.update(|_, cx| super::super::github::set_sample_signed_in(signed_in, cx));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        cx
    }

    fn press(cx: &mut gpui::VisualTestContext, sel: &'static str) {
        let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel}"));
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }

    /// Signed out of GitHub, Import's From GitHub card asks for no token: its one button is Sign in, which opens
    /// Profile's GitHub sign-in.
    #[gpui::test]
    fn signed_out_the_github_card_offers_sign_in_not_a_token(cx: &mut gpui::TestAppContext) {
        let cx = import_page(cx, false);
        assert!(cx.debug_bounds("import-github").is_some(), "the From GitHub card is on Import");
        assert!(cx.debug_bounds("import-github-repo-harbor-labs/site").is_none(), "no repositories signed out");
        press(cx, "import-github-sign-in");
        assert!(cx.debug_bounds("profile-github-sign-in").is_some(), "Sign in lands on Profile's GitHub sign-in");
    }

    /// Signed in, the account's repositories are listed, each with Import; Import brings it into the workspace the
    /// person is in and the row says so.
    #[gpui::test]
    fn signed_in_a_repository_imports_into_the_workspace(cx: &mut gpui::TestAppContext) {
        let cx = import_page(cx, true);
        for r in super::sample() {
            let key = r.full_name.replace('/', "-");
            let sel: &'static str = Box::leak(format!("import-github-{key}-import").into_boxed_str());
            assert!(cx.debug_bounds(sel).is_some(), "{}: its Import", r.full_name);
        }
        assert!(cx.debug_bounds("import-github-sign-in").is_none(), "signed in: no Sign in");
        press(cx, "import-github-harbor-labs-site-import");
        assert!(cx.debug_bounds("import-github-harbor-labs-site-in").is_some(), "the row says where it went");
        assert_eq!(cx.update(|_, cx| super::got("harbor-labs/site", cx)), Some(super::Got::In("Harbor".into())));
        assert!(cx.debug_bounds("import-github-harbor-labs-api-import").is_some(), "the others still offer Import");
    }
}
