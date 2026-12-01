//! #1034: Settings > Providers draws one row per connected account with the plan its CLI's own status reads back
//! (the repo's fake claude and codex, never a real CLI or account), and the Add provider dialog starts the CLI login the
//! page already has.

use std::time::Duration;

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::seq_shell::accounts::NewAccount;
use nova_kit::motion;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

/// Frames on a virtual clock until `done`, letting the back end's own threads run between them. At most about 5 s.
/// The clock goes on from where the last frame left it, never back to the wall clock: a motion's progress is the
/// frames drawn, the same on a fast machine as on a slow one.
fn settle(cx: &mut VisualTestContext, done: impl Fn(&mut VisualTestContext) -> bool) {
    let mut t = motion::now();
    for _ in 0..250 {
        t += Duration::from_millis(50);
        motion::set_virtual_now(Some(t));
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        if done(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn boot(cx: &mut TestAppContext, tag: &str) -> std::sync::Arc<nova_data::Api> {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_fakes(tag);
    // A computer has its home folder: the setup's sign-in runs the CLI's login there.
    std::fs::create_dir_all(&booted.paths.home).expect("the test home");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        // As the app does at launch (app/src/main.rs): no page starts the check of the agent programs.
        nova_scenes::pages::settings::clis::at_launch(cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

#[gpui::test]
fn each_connected_account_is_a_row_with_the_plan_its_cli_reads_back(cx: &mut TestAppContext) {
    let api = boot(cx, "1034-plans");
    // Two accounts signed in outside the app's Connect (as adopted ones are): no plan stored yet.
    let work = api
        .accounts_add("claude", "Work", NewAccount::CliSignIn)
        .unwrap();
    let home = api
        .accounts_add("claude", "Home", NewAccount::CliSignIn)
        .unwrap();
    for (a, status) in [
        (
            &work,
            r#"{"subscriptionType": "max", "rateLimitTier": "default_claude_max_20x"}"#,
        ),
        (&home, r#"{"subscriptionType": "pro"}"#),
    ] {
        std::fs::create_dir_all(&a.home).unwrap();
        std::fs::write(a.home.join(".signed-in"), "").unwrap();
        // The fake CLI's own `auth status` fields (a fixture of the fake, never a credential).
        std::fs::write(a.home.join(".fake-status.json"), status).unwrap();
    }
    let (_nova, cx) = cx.add_window_view(move |_, _| {
        Nova::new(Route::SettingsPage("providers/claude".into()), Chrome::Mac)
    });
    let (w, h) = (
        format!("acct-plan-{}:Max 20x", work.id),
        format!("acct-plan-{}:Claude Pro", home.id),
    );
    let (w2, h2) = (w.clone(), h.clone());
    settle(cx, move |cx| {
        cx.debug_bounds(Box::leak(w2.clone().into_boxed_str()))
            .is_some()
            && cx
                .debug_bounds(Box::leak(h2.clone().into_boxed_str()))
                .is_some()
    });
    for (a, sel) in [(&work, w), (&home, h)] {
        assert!(
            cx.debug_bounds(Box::leak(format!("acct-state-{}", a.id).into_boxed_str()))
                .is_some(),
            "{}'s row is drawn",
            a.label
        );
        assert!(
            cx.debug_bounds(Box::leak(sel.clone().into_boxed_str()))
                .is_some(),
            "{} shows the plan its CLI read back: {sel}",
            a.label
        );
    }
}

#[gpui::test]
fn the_add_provider_pill_starts_the_clis_own_login(cx: &mut TestAppContext) {
    let api = boot(cx, "1034-add");
    let (_nova, cx) = cx.add_window_view(move |_, _| {
        Nova::new(Route::SettingsPage("providers".into()), Chrome::Mac)
    });
    cx.update(|window, _| window.activate_window());
    settle(cx, |cx| cx.debug_bounds("provider-add").is_some());
    let pill = cx
        .debug_bounds("provider-add")
        .expect("the Add provider pill is drawn");
    cx.simulate_click(pill.center(), Modifiers::none());
    settle(cx, |cx| cx.debug_bounds("add-cli-codex").is_some());
    let item = cx
        .debug_bounds("add-cli-codex")
        .expect("the dialog's provider grid has Codex");
    cx.simulate_click(item.center(), Modifiers::none());
    // Contract change (provider add flow, Nov 24): Continue leads to the setup, whose Sign in is the CLI's own login,
    // then the one test run and Save.
    let press = |cx: &mut VisualTestContext, sel: &'static str| {
        settle(cx, |cx| cx.debug_bounds(sel).is_some());
        let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
        cx.simulate_click(b.center(), Modifiers::none());
    };
    // Contract change (Max, Nov 27 2026 walk): Continue lands on the setup, with no Name step.
    press(cx, "add-continue:Continue with ChatGPT");
    press(cx, "add-setup-signin:Sign in");
    settle(cx, |cx| cx.debug_bounds("add-setup-signin:Sign in").is_none() && cx.debug_bounds("add-setup-signin:Signing in").is_none());
    press(cx, "add-run-test:Run test");
    settle(cx, |cx| cx.debug_bounds("add-test-passed").is_some());
    press(cx, "add-go:Save");
    let a2 = api.clone();
    // The login's last step reads the plan back; until then the new account has none.
    settle(cx, move |_| {
        a2.accounts_list()
            .unwrap()
            .iter()
            .any(|p| p.provider == "codex" && p.accounts.iter().any(|a| a.plan.is_some()))
    });
    let codex = api
        .accounts_list()
        .unwrap()
        .into_iter()
        .find(|p| p.provider == "codex")
        .expect("the fake codex's login made an account");
    assert_eq!(
        codex.accounts[0].plan.as_deref(),
        Some("ChatGPT Pro"),
        "the login reads the plan back from the CLI"
    );
    // Contract change (provider add flow, Nov 24): the login's progress is the setup's Sign-in row; Save closes the
    // dialog onto the saved provider's row.
    settle(cx, |cx| cx.debug_bounds("provider-codex:selected").is_some());
    // A closed dialog still draws while it fades out (its exit, 160 ms): run that motion out before reading the frame,
    // as the kit asks of a check right after a surface closes.
    motion::run_out();
    frames(cx);
    assert!(cx.debug_bounds("provider-add-dialog").is_none(), "Save closes the dialog");
    assert!(cx.debug_bounds("provider-codex:selected").is_some(), "the saved Codex row is listed and open");
}

fn drawn(cx: &mut VisualTestContext, sel: String) -> bool {
    cx.debug_bounds(Box::leak(sel.into_boxed_str())).is_some()
}

/// Draws a few more frames, so a value just stored reaches the page.
fn frames(cx: &mut VisualTestContext) {
    cx.update(|_, cx| cx.refresh_windows());
    let n = std::cell::Cell::new(0);
    settle(cx, |_| {
        n.set(n.get() + 1);
        n.get() >= 4
    });
}

/// A CLI account whose fake `auth status` reports `status` (a fixture of the fake, never a credential).
fn signed_in(api: &nova_data::Api, name: &str, status: &str) -> nova_data::seq_accounts::Account {
    let a = api
        .accounts_add("claude", name, NewAccount::CliSignIn)
        .unwrap();
    std::fs::create_dir_all(&a.home).unwrap();
    std::fs::write(a.home.join(".signed-in"), "").unwrap();
    std::fs::write(a.home.join(".fake-status.json"), status).unwrap();
    a
}

#[gpui::test]
fn two_accounts_of_one_provider_draw_two_rows_when_opened(cx: &mut TestAppContext) {
    let api = boot(cx, "1034-rows");
    let work = signed_in(&api, "Work", r#"{"subscriptionType": "max"}"#);
    let home = signed_in(&api, "Home", r#"{"subscriptionType": "pro"}"#);
    // A folded provider is one row now (owner, Nov 17): its accounts draw only under the opened provider.
    let (_nova, cx) = cx.add_window_view(move |_, _| {
        Nova::new(Route::SettingsPage("providers/claude".into()), Chrome::Mac)
    });
    let ids = [work.id.clone(), home.id.clone()];
    settle(cx, |cx| ids.iter().all(|i| drawn(cx, format!("acct-{i}"))));
    for a in [&work, &home] {
        assert!(
            drawn(cx, format!("acct-{}", a.id)),
            "{}'s own row is drawn",
            a.label
        );
        assert!(
            drawn(cx, format!("acct-state-{}", a.id)),
            "{}'s status is drawn",
            a.label
        );
    }
}

/// Contract change (Max, Nov 27 2026 walk: "Doesn't show me the email I signed in on"): the email 1034 hid behind the
/// plan chip is on the row.
#[gpui::test]
fn the_row_shows_the_signed_in_email_beside_the_plan(
    cx: &mut TestAppContext,
) {
    let api = boot(cx, "1034-email");
    let a = signed_in(
        &api,
        "Work",
        r#"{"email": "max@example.com", "subscriptionType": "max", "rateLimitTier": "default_claude_max_20x"}"#,
    );
    let (_nova, cx) = cx.add_window_view(move |_, _| {
        Nova::new(Route::SettingsPage("providers/claude".into()), Chrome::Mac)
    });
    cx.update(|window, _| window.activate_window());
    let (chip, email) = (
        format!("acct-plan-{}:Max 20x", a.id),
        format!("acct-email-{}", a.id),
    );
    let plan = chip.clone();
    // The plan and the email arrive together from the CLI's status; wait for both to be stored.
    let a2 = api.clone();
    settle(cx, move |cx| {
        drawn(cx, plan.clone())
            && a2
                .accounts_list()
                .unwrap()
                .iter()
                .flat_map(|p| &p.accounts)
                .any(|r| r.identity.is_some())
    });
    frames(cx);
    assert!(drawn(cx, chip), "the plan stays");
    assert!(drawn(cx, email), "and the email is beside it");
}

/// Owner, walk Nov 29 16:22, shot 13 ("right away you can see the issues here"): on a narrow window the plan and a long
/// email kept their width and the account's name gave way to "Co...". The name keeps its words; the email is what cuts.
#[gpui::test]
fn a_narrow_row_keeps_the_account_name_and_cuts_the_email(cx: &mut TestAppContext) {
    let api = boot(cx, "p3-narrow-acct");
    let a = signed_in(
        &api,
        "Work laptop",
        r#"{"email": "someone.with.a.long.address@example-company.com", "subscriptionType": "max", "rateLimitTier": "default_claude_max_20x"}"#,
    );
    let (_nova, cx) = cx.add_window_view(move |_, _| {
        Nova::new(Route::SettingsPage("providers/claude".into()), Chrome::Mac)
    });
    cx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_MIN_W), gpui::px(nova_kit::units::WINDOW_H)));
    let (email, a2) = (format!("acct-email-{}", a.id), api.clone());
    let e2 = email.clone();
    settle(cx, move |cx| {
        drawn(cx, e2.clone())
            && a2.accounts_list().unwrap().iter().flat_map(|p| &p.accounts).any(|r| r.identity.is_some())
    });
    frames(cx);
    let b = |cx: &mut VisualTestContext, s: String| cx.debug_bounds(Box::leak(s.into_boxed_str())).unwrap();
    let (label, clip) = (b(cx, format!("acct-{}-title-label", a.id)), b(cx, format!("acct-{}-title-clip", a.id)));
    assert!(clip.size.width + gpui::px(0.5) >= label.size.width, "the name is cut: {} of {}", f32::from(clip.size.width), f32::from(label.size.width));
    let row = b(cx, format!("acct-{}", a.id));
    let mail = b(cx, email);
    assert!(mail.right() <= row.right(), "the email stays in its row");
}

#[gpui::test]
fn a_row_with_no_plan_still_shows_its_email_but_the_head_does_not(cx: &mut TestAppContext) {
    let api = boot(cx, "1034-noplan");
    // The CLI reports an email and no subscription: the row has an identity and no plan.
    let a = signed_in(&api, "Work", r#"{"email": "max@example.com"}"#);
    let (_nova, cx) = cx.add_window_view(move |_, _| {
        Nova::new(Route::SettingsPage("providers/claude".into()), Chrome::Mac)
    });
    let (id, a2) = (a.id.clone(), api.clone());
    settle(cx, move |cx| {
        drawn(cx, format!("acct-{id}"))
            && a2
                .accounts_list()
                .unwrap()
                .iter()
                .flat_map(|p| &p.accounts)
                .any(|r| r.identity.is_some())
    });
    let row = api
        .accounts_list()
        .unwrap()
        .into_iter()
        .flat_map(|p| p.accounts)
        .find(|r| r.id == a.id)
        .unwrap();
    assert!(
        (row.plan.is_none(), row.identity.is_some()) == (true, true),
        "the fixture: an email and no plan: {row:?}"
    );
    frames(cx);
    assert!(
        drawn(cx, format!("acct-state-{}", a.id)),
        "the row is drawn"
    );
    // Contract change (Max, Nov 27 2026 walk): the account row names who is signed in, plan or no plan.
    assert!(
        drawn(cx, format!("acct-email-{}", a.id)),
        "no plan: the email is on the row"
    );
    // The provider's head row says no plan, and never the email (it said the email before 1034's review).
    assert!(
        drawn(cx, "provider-claude-says:".into()),
        "the head row has no plan words"
    );
    assert!(
        !drawn(cx, "provider-claude-says:max@example.com".into()),
        "the head row does not say the email"
    );
    // Before 1034 the row showed the email as its plan, unhidden.
    assert!(
        !drawn(cx, format!("acct-plan-{}:max@example.com", a.id)),
        "no plan: the email is not the row's plan"
    );
}

/// Contract change (Max, Nov 27 2026 walk): nothing to reveal, so leaving and reopening the page keeps the email.
#[gpui::test]
fn the_email_is_still_shown_after_leaving_and_reopening_the_page(cx: &mut TestAppContext) {
    let api = boot(cx, "1034-leave");
    let a = signed_in(
        &api,
        "Work",
        r#"{"email": "max@example.com", "subscriptionType": "max", "rateLimitTier": "default_claude_max_20x"}"#,
    );
    let (nova, cx) = cx.add_window_view(move |_, _| {
        Nova::new(Route::SettingsPage("providers/claude".into()), Chrome::Mac)
    });
    cx.update(|window, _| window.activate_window());
    let (chip, email) = (
        format!("acct-plan-{}:Max 20x", a.id),
        format!("acct-email-{}", a.id),
    );
    let (c2, a2) = (chip.clone(), api.clone());
    settle(cx, move |cx| {
        drawn(cx, c2.clone())
            && a2
                .accounts_list()
                .unwrap()
                .iter()
                .flat_map(|p| &p.accounts)
                .any(|r| r.identity.is_some())
    });
    frames(cx);
    assert!(drawn(cx, email.clone()), "the email is shown");
    for slug in ["general", "providers/claude"] {
        nova.update(cx, |v, cx| {
            v.route = Route::SettingsPage(slug.into());
            cx.notify();
        });
        frames(cx);
    }
    settle(cx, |cx| drawn(cx, chip.clone()));
    assert!(
        drawn(cx, email),
        "the page was left and reopened: the email is still shown"
    );
}
