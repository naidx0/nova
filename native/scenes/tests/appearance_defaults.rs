//! Review 8 (Nov 20 2026, Settings > Appearance: "make sure the default is open ... leave it at five, medium text"): a
//! person who never touched Appearance gets the sidebar's sections open, five rows in each before See all, and Medium
//! text. Persistence is off in tests, so these are the defaults, not a saved choice.

use gpui::TestAppContext;
use nova_kit::typeface::TextSize;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

#[gpui::test]
fn a_fresh_app_opens_its_sections_with_five_rows_in_medium_text(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    assert!(nova_scenes::pages::foundations::settings::get("settings.rows_per_section").is_none(), "control: nothing saved");
    assert_eq!(nova_scenes::pages::settings::rows_per_section(), 5, "five rows a section");
    assert_eq!(TextSize::default(), TextSize::Default, "Medium text");
    let (nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    let collapsed = nova.read_with(cx, |n, _| n.collapsed.clone());
    assert!(!collapsed.is_empty() && collapsed.iter().all(|c| !c), "every section open: {collapsed:?}");
}
