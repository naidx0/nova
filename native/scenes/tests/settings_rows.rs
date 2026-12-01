//! Settings rows: a grey second line only where it says what the title cannot (owner, Nov 19 and Nov 20: "the grey
//! second lines are too much"; "no line under a row that says what its title already says").

use gpui::TestAppContext;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

/// General's Confirmations switches are the keys the sidebar's Delete and Archive read (#2068): delete asks by default,
/// archive does not, and a click flips the stored value.
#[gpui::test]
fn the_confirmation_switches_are_the_sidebars_keys(cx: &mut TestAppContext) {
    use nova_scenes::pages::foundations::sidebar_menu::{CONFIRM_ARCHIVE, CONFIRM_DELETE};
    use nova_scenes::pages::settings::state;
    cx.update(nova_kit::theme::init);
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("general".into()), Chrome::Mac));
    vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1600.)));
    vcx.run_until_parked();
    let on = |vcx: &mut gpui::VisualTestContext, key: &'static str| vcx.update(|_, cx| state::ui(cx).store.app(key).on());
    assert!(on(vcx, CONFIRM_DELETE) && !on(vcx, CONFIRM_ARCHIVE), "delete asks by default, archive does not");
    let b = vcx.debug_bounds("c-archive-right").expect("the archive switch");
    vcx.simulate_click(b.center(), gpui::Modifiers::none());
    vcx.run_until_parked();
    assert!(on(vcx, CONFIRM_ARCHIVE), "the click turns archive confirmation on");
    assert!(on(vcx, CONFIRM_DELETE), "and leaves delete as it was");
}

/// Each page's rows that carry a second line, and the rows that must not.
const LINES: [(&str, &[&str], &[&str]); 4] = [
    ("general", &["c-delete", "c-archive", "a-author"], &["start-login", "restore", "language", "a-parallel", "a-timeout"]),
    ("notifications", &["n-waiting", "q-urgent"], &["n-mentions", "n-finished", "n-failed", "n-digest", "q-on", "q-from"]),
    ("appearance", &[], &["theme-row", "accent-row", "text-size", "rows-per-section", "bigger-pilot-rows", "two-line-threads", "marks", "code-font-family-row", "code-font-size-row", "steps-of-a-run", "motion-row", "diff-layout-row", "diff-wrap", "diff-words", "diff-line-height-row"]),
    ("voice", &[], &["v-mode", "v-shortcut", "v-mic", "v-interrupt", "v-speed", "v-aloud", "v-transcription", "v-language"]),
];

fn detail(id: &str) -> &'static str {
    Box::leak(format!("{id}-detail").into_boxed_str())
}

#[gpui::test]
fn a_grey_line_only_where_it_says_what_the_title_cannot(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    for (slug, with, without) in LINES {
        let (_nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage(slug.into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1600.)));
        vcx.run_until_parked();
        for id in with.iter().chain(without.iter()) {
            assert!(vcx.debug_bounds(id).is_some(), "{slug}: {id} is drawn");
        }
        let missing: Vec<&str> = with.iter().copied().filter(|id| vcx.debug_bounds(detail(id)).is_none()).collect();
        assert!(missing.is_empty(), "{slug}: these say what the title cannot, and lost their line: {missing:?}");
        let extra: Vec<&str> = without.iter().copied().filter(|id| vcx.debug_bounds(detail(id)).is_some()).collect();
        assert!(extra.is_empty(), "{slug}: a second line that restates its title: {extra:?}");
        if slug == "voice" {
            // Pointcast (Mac only) sits on the same left edge as the rows under it.
            if let Some(pc) = vcx.debug_bounds("v-pointcast-title") {
                let mode = vcx.debug_bounds("v-mode-title").expect("Mode's title");
                assert_eq!(pc.left(), mode.left(), "Pointcast's title lines up with Mode's");
            }
        }
    }
}
