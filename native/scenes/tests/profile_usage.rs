//! The profile row bottom-left opens the usage popover (B13): one row per signed-in provider with each window it
//! reports, its percent and a countdown to its reset (Max, Nov 30); a row opens the Usage page.

use gpui::{Modifiers, TestAppContext};
use nova_kit::overlays;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

#[gpui::test]
fn the_profile_row_opens_each_accounts_usage_and_a_row_goes_to_usage(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (view, cx) = cx.add_window_view(move |_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    assert!(cx.update(|_, cx| overlays::open_id(cx)).is_none());
    // Contract change: a click on your face opens your picture now, so the usage popover opens from its own pill.
    let mark = cx.debug_bounds("sb-usage-btn").expect("the usage pill");
    cx.simulate_click(mark.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| overlays::open_id(cx)).as_deref(), Some("usage-corner"));
    for _ in 0..2 {
        std::thread::sleep(std::time::Duration::from_millis(300));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
    }
    for id in ["acc_claude_work", "acc_codex_personal"] {
        let sel: &'static str = Box::leak(format!("usage-row-{id}").into_boxed_str());
        assert!(cx.debug_bounds(sel).is_some(), "a row for {id}");
    }
    // Max, Nov 25 (was Nov 23's one quiet line): the popover shows only accounts with limit data, no sentence about the rest.
    assert!(cx.debug_bounds("usage-row-acc_claude_key").is_none() && cx.debug_bounds("usage-none").is_none());
    // Contract change (Max, Nov 30 2026 00:41: "just the percentage. You don't have to use the word use"; was "38%
    // used"): each window of the account in use says its share used, the sample's Claude session at 71% and Codex's
    // month at 33%.
    for sel in ["usage-pct-acc_claude_work-session:71%", "usage-pct-acc_claude_work-weekly:20%", "usage-pct-acc_codex_personal-monthly:33%"] {
        assert!(cx.debug_bounds(sel).is_some(), "{sel}");
    }
    assert!(cx.debug_bounds("usage-none-acc_claude_key").is_none(), "an account not in use is not named");
    assert!(cx.debug_bounds("usage-left-acc_claude_key").is_none());
    // Contract change (Max, Nov 30 2026: "at the foot, See usage"; was Nov 27's no footer link): the foot opens Usage,
    // and the row itself still does.
    assert!(cx.debug_bounds("usage-open").is_none() && cx.debug_bounds("usage-see").is_some());
    let row = cx.debug_bounds("usage-row-acc_claude_work").unwrap();
    cx.simulate_click(row.center(), Modifiers::none());
    cx.run_until_parked();
    std::thread::sleep(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    cx.update(|w, _| w.refresh());
    assert!(cx.update(|_, cx| overlays::open_id(cx)).is_none(), "the popover closes");
    assert_eq!(view.read_with(cx, |n, _| n.route.clone()), Route::Home);
    assert!(cx.update(|_, cx| nova_scenes::pages::home::state(cx).tab == nova_scenes::pages::home::Tab::Usage));
}

/// Contract change (Max, Nov 30 2026: "one small ring per signed-in provider"; was A4's one segment per attached
/// account): the footer reads one ring per signed-in provider, filled by the window nearest its limit. The sample's
/// Claude (its session 71% used), Codex (33% of its month), Cursor (no window) and Antigravity (100% of its Gemini week).
#[test]
fn the_ring_reads_a_used_share_per_account() {
    use nova_scenes::pages::foundations::usage_corner::{marks, sample_providers};
    let m = marks(&sample_providers());
    let got: Vec<(&str, Option<u32>)> = m.iter().map(|m| (m.logo.as_ref(), m.used.map(|u| (u * 100.0).round() as u32))).collect();
    assert_eq!(got, [("claude", Some(71)), ("codex", Some(33)), ("cursor", None), ("antigravity", Some(100))]);
}

/// UX batch 3: the rings sit quietly at the profile row's right end when an account is attached (one per provider since
/// Max's Nov 30 call).
#[gpui::test]
fn the_footer_draws_the_usage_ring_inside_the_profile_row(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (_view, cx) = cx.add_window_view(move |_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    let profile = cx.debug_bounds("profile").expect("the profile row");
    let gear = cx.debug_bounds("sb-glyph-settings").expect("the settings gear");
    for sel in ["sb-usage-mark-antigravity", "sb-usage-mark-claude", "sb-usage-mark-codex"] {
        let ring = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel}: a provider's ring in the footer"));
        assert!(ring.right() <= profile.right() && ring.right() < gear.left(), "the ring is tucked inside the row, before the gear: {ring:?} {profile:?} {gear:?}");
    }
    assert!(cx.debug_bounds("sb-pages").is_none(), "the Customize palette left the footer");
}

#[test]
fn the_words_read_percent_left_and_resets_in() {
    use nova_scenes::pages::foundations::usage_corner::{left_text, reset_text, Limit};
    let l = Limit { left_pct: 62, resets_in_min: Some(180) };
    assert_eq!((left_text(l).as_str(), reset_text(l).as_str()), ("62% left", "resets in 3h"));
}

#[test]
fn the_reset_words_at_the_three_boundaries() {
    use nova_scenes::pages::foundations::usage_corner::{limit_from, reset_text, Limit};
    let t = |m: Option<u32>| reset_text(Limit { left_pct: 50, resets_in_min: m });
    assert_eq!((t(Some(4)).as_str(), t(Some(5)).as_str()), ("resets soon", "resets in 5m"));
    assert_eq!((t(Some(59)).as_str(), t(Some(60)).as_str()), ("resets in 59m", "resets in 1h"));
    assert_eq!((t(Some(2879)).as_str(), t(Some(2880)).as_str()), ("resets in 47h", "resets in 2d"));
    assert_eq!(t(None), "resets soon");
    let l = limit_from(40.0, Some(1_000_000 + 3 * 3_600_000), 1_000_000);
    assert_eq!((l.left_pct, l.resets_in_min), (60, Some(180)));
    assert_eq!(limit_from(39.6, None, 0).left_pct, 60);
}

#[gpui::test]
fn the_popover_shows_the_real_plan_limits_it_is_given(cx: &mut TestAppContext) {
    use nova_data::seq_shell::accounts::{AccountPlanLimit, PlanLimit};
    use nova_data::seq_usage::WindowKind;
    cx.update(nova_kit::init);
    let now = nova_data::jiff::Timestamp::now().as_millisecond();
    let reset_at = now + 3 * 3_600_000 + 30_000;
    cx.update(|cx| {
        // The window the popover draws, as `Api::account_limits` reads it.
        let window = nova_data::seq_usage::Window { id: "five_hour".into(), kind: nova_data::seq_usage::LimitKind::Session, label: "Session".into(), used_pct: 40.0, resets_at: Some(reset_at), window_mins: Some(300), observed_at: now };
        nova_scenes::pages::foundations::usage_corner::set_fake_windows(
            vec![nova_data::seq_shell::accounts::AccountLimits { account_id: "acc_claude_work".into(), provider: "claude".into(), account_label: "Work".into(), plan: None, state: nova_data::seq_shell::accounts::LimitState::Fresh, reason: None, windows: vec![window] }],
            cx,
        );
        nova_scenes::pages::foundations::usage_corner::set_fake_limits(
            vec![
                AccountPlanLimit {
                    account_id: "acc_claude_work".into(),
                    limit: Some(PlanLimit { provider: "claude".into(), account_label: "Work".into(), plan: None, used_pct: 40.0, window: WindowKind::FiveHour, resets_at: Some(now + 3 * 3_600_000 + 30_000) }),
                    reason: Some(nova_data::seq_usage::ProbeReason::Ok),
                    state: nova_data::seq_shell::accounts::LimitState::Fresh,
                },
                AccountPlanLimit {
                    account_id: "acc_claude_key".into(),
                    limit: None,
                    reason: Some(nova_data::seq_usage::ProbeReason::NoPlanLimits),
                    state: nova_data::seq_shell::accounts::LimitState::Unknown { why: nova_data::seq_shell::accounts::NoNumber::Probe(nova_data::seq_usage::ProbeReason::NoPlanLimits) },
                },
            ],
            cx,
        )
    });
    let (_view, cx) = cx.add_window_view(move |_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    // Contract change: a click on your face opens your picture now, so the usage popover opens from its own pill.
    let mark = cx.debug_bounds("sb-usage-btn").expect("the usage pill");
    cx.simulate_click(mark.center(), Modifiers::none());
    cx.run_until_parked();
    for _ in 0..2 {
        std::thread::sleep(std::time::Duration::from_millis(300));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
    }
    use nova_scenes::pages::foundations::usage_corner::{countdown, entries, left_text, reset_text};
    let e = cx.update(|_, cx| entries(cx));
    let work = e.iter().find(|x| x.id == "acc_claude_work").and_then(|x| x.limit).expect("a limit");
    assert_eq!((left_text(work).as_str(), reset_text(work).as_str()), ("60% left", "resets in 3h"));
    // Contract change (Max, Nov 30 2026 00:41: the percent alone and a countdown to the reset; was "40% used" and
    // "resets 3:40 PM"): the row says the window it was given.
    assert!(cx.debug_bounds("usage-pct-acc_claude_work-five_hour:40%").is_some());
    let resets: &'static str = Box::leak(format!("usage-countdown-acc_claude_work-five_hour:{}", countdown(reset_at, now).unwrap()).into_boxed_str());
    assert!(cx.debug_bounds(resets).is_some(), "{resets}");
    assert!(cx.debug_bounds("usage-reset-acc_claude_work").is_none());
    assert!(cx.debug_bounds("usage-none-acc_claude_key").is_none(), "the popover does not name the key (Nov 25); its reason stays in the data");
    let key = e.iter().find(|x| x.id == "acc_claude_key").expect("the key");
    assert_eq!(nova_scenes::pages::foundations::usage_corner::none_text(key.why), "API key, no plan limits", "the probe's reason, not a bare No limit data");
    assert!(cx.debug_bounds("usage-none-acc_codex_personal").is_none(), "an account the feed lacks is not named either");
}
