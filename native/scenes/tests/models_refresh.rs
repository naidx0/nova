//! Provider doctor, person-driven: opening the app never checks every CLI or refreshes model lists at launch. The
//! launch hook only follows a check's result; a one-provider check files only that provider's row. A test back end
//! uses the repo's fake CLIs and never spawns the person's own.

use std::time::{Duration, Instant};

use gpui::{TestAppContext, VisualTestContext};
use nova_kit::motion;
use nova_scenes::pages::settings::clis;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn settle(cx: &mut VisualTestContext, done: impl Fn(&mut VisualTestContext) -> bool) -> bool {
    let mut t = Instant::now();
    for _ in 0..250 {
        t += Duration::from_millis(50);
        motion::set_virtual_now(Some(t));
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        if done(cx) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[gpui::test]
fn the_app_scans_nothing_at_launch_and_a_check_files_only_that_provider(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_fakes("providers-no-launch-scan");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    assert!(
        api.provider_status().is_empty(),
        "nothing was checked at boot"
    );

    let (_nova, vcx) =
        cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("appearance".into()), Chrome::Mac));
    vcx.run_until_parked();
    vcx.update(|_, cx| clis::at_launch(cx));
    vcx.run_until_parked();
    assert!(
        api.provider_status().is_empty(),
        "the launch hook starts no scan"
    );

    vcx.update(|_, cx| {
        let _ = clis::clis(cx);
        clis::refresh_one("claude", cx);
    });
    assert!(
        settle(vcx, |_| !api.provider_status().is_empty()),
        "the asked provider check finishes"
    );
    let kinds: Vec<String> = api
        .provider_status()
        .into_iter()
        .map(|r| r.provider)
        .collect();
    assert_eq!(
        kinds,
        ["claude"],
        "only the provider the person asked about was checked"
    );
}
