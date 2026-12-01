// Review of PR 1259 (adopted), the person's seat after upgrading from origin/main (the interim build). Included at the end of
// native/scenes/tests/settings_real.rs (`#[path = ..] mod rev1259;`). Temp app data only (`boot_temp`).
use super::*;

/// Rule 7: Tools says "Your tools are read only now". A connector the interim build saved carries an explicit
/// `["read","draft","write"]` (main serializes `grants` on every save), so after the upgrade the notice shows while
/// the very row it points at still has Draft and Write on.
#[gpui::test]
fn rev_the_read_only_notice_is_true_for_a_row_the_interim_build_saved(cx: &mut TestAppContext) {
    use nova_data::sequence_core::connectors::{self as cx_, Kind, Scope};
    // Adopted: the row is in the store before the app opens it (the upgrade), so the boot's one-time flip sees it.
    let mut c = None;
    let api = boot_seeded(cx, "rev1259-interim-row", |s| {
        let d = cx_::Draft { name: "GitHub".into(), kind: Kind::Http, url: "https://api.githubcopilot.com/mcp/".into(), ..Default::default() };
        let mut row = cx_::add(s, &cx_::MemSecrets::default(), &d, &[]).unwrap();
        // What the interim build's `add` wrote for this connector.
        row.grants = [Scope::Read, Scope::Draft, Scope::Write].into();
        s.put_connector(&row).unwrap();
        c = Some(row);
    });
    let c = c.unwrap();
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<Ui>().reload()
    });
    let (_nova, vcx) = cx.add_window_view(|_, _| nova_scenes::Nova::new(nova_shell::Route::SettingsPage("tools".into()), nova_shell::Chrome::Mac));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("grants-notice").is_some(), "the notice shows after the upgrade");
    let drawn = real::connectors(&api).into_iter().find(|r| r.id == c.id).unwrap().grants;
    assert_eq!(
        drawn,
        cx_::read_only(),
        "Tools says \"Your tools are read only now\" while this row's pills show {drawn:?}"
    );
}
