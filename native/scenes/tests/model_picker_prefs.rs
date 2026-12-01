//! #1034 review: every way into the one model picker reads Settings' starred and hidden models again as it opens (the
//! composer's model chip, the "+" menu, DM settings), so a change on Settings > Providers shows at the next open. Its own
//! test binary: it points the UI settings at a test folder for the whole process.

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_data::testing::TestDir;
use nova_kit::overlays::{Align, Placement, Rect, Side};
use nova_scenes::pages::foundations::composer::{self, OnPick, Picker, Variant};
use nova_scenes::pages::foundations::settings;

/// The keys providers.rs saves under (its module is crate-private).
const STARRED_KEY: &str = "models.starred";
const HIDDEN_KEY: &str = "models.hidden";

fn prefs(vcx: &mut VisualTestContext, pick: &Entity<Picker>) -> (BTreeSet<String>, BTreeSet<String>) {
    vcx.update(|_, cx| {
        let p = pick.read(cx);
        (p.starred.clone(), p.hidden.clone())
    })
}

fn set(starred: &str, hidden: &str) {
    settings::set(STARRED_KEY, starred);
    settings::set(HIDDEN_KEY, hidden);
}

fn ids(s: &str) -> BTreeSet<String> {
    [s.to_string()].into()
}

#[gpui::test]
fn every_way_into_the_model_picker_reads_settings_stars_and_hides_again(cx: &mut TestAppContext) {
    let dir = TestDir::new(format!("1034q-prefs-{}", std::process::id()));
    std::env::set_var("SEQUENCE_DATA", dir.path());
    settings::enable_for_this_test();
    cx.update(nova_kit::theme::init);
    let vcx = cx.add_empty_window();
    let pick = vcx.update(|_, cx| composer::shared_picker(cx));
    assert_eq!(prefs(vcx, &pick), (BTreeSet::new(), BTreeSet::new()), "nothing starred or hidden yet");
    let on_pick = || -> OnPick { Rc::new(|_, _, _, _, _, _| {}) };
    let anchor = Rect::new(400.0, 600.0, 120.0, 28.0);
    let placement = Placement::new(Side::Top, Align::Start);

    // The composer's model chip (and every caller of open_model_selector).
    set("claude-haiku-5-5", "claude-sonnet-5-5");
    vcx.update(|w, cx| composer::open_model_selector(anchor, placement, "", on_pick(), None, w, cx));
    assert_eq!(prefs(vcx, &pick), (ids("claude-haiku-5-5"), ids("claude-sonnet-5-5")), "the chip's menu reads them on open");

    // The composer's "+" menu (its Model submenu).
    set("claude-opus-5-5", "claude-haiku-5-5");
    vcx.update(|w, cx| {
        composer::open_menu_at(Variant::Add, anchor, placement, true, None, w, cx);
    });
    assert_eq!(prefs(vcx, &pick), (ids("claude-opus-5-5"), ids("claude-haiku-5-5")), "the + menu reads them on open");

    // DM settings (point_at).
    set("claude-sonnet-5-5", "claude-opus-5-5");
    vcx.update(|_, cx| {
        composer::point_at("", on_pick(), cx);
    });
    assert_eq!(prefs(vcx, &pick), (ids("claude-sonnet-5-5"), ids("claude-opus-5-5")), "DM settings read them on open");
}
