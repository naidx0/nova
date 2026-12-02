//! Reviewer cases for #1050 (PR 1067), written before reading the builder's tests.
use super::*;
use gpui::{point, px, size, Context, Modifiers, Render, TestAppContext, VisualTestContext};

struct View(&'static str);
impl Render for View {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().child(page(self.0, w, cx)).child(overlays::layer(cx))
    }
}

/// A temp store with Personal plus `names` (made by "me"); returns (api, personal id, ids).
fn boot(cx: &mut TestAppContext, tag: &str, names: &[&str]) -> (std::sync::Arc<nova_data::Api>, String, Vec<String>) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp(tag);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap()).clone();
    let ids = names.iter().map(|n| api.workspaces_create((*n).into(), "me".into()).unwrap().id).collect();
    let personal = api.store.lock().unwrap().personal_workspace().unwrap();
    (api, personal, ids)
}

fn names(api: &nova_data::Api) -> Vec<String> {
    api.workspaces_list(None).unwrap().into_iter().map(|w| w.name).collect()
}

/// R1: Personal can never be deleted (core refuses it); the page must say so in plain words, not ask and then fail.
#[gpui::test]
fn r1_personal_is_refused_in_plain_words_not_asked(cx: &mut TestAppContext) {
    let (_api, personal, _) = boot(cx, "rev1067-r1", &["Acme"]);
    cx.update(|cx| {
        start_delete(&personal, cx);
        assert!(matches!(edit(cx), Edit::Refused(..)), "Personal (undeletable) must be refused up front, got the ask");
    });
}

/// R2: delete asks first, Cancel keeps everything, confirm removes only that workspace; the last one is refused.
#[gpui::test]
fn r2_delete_is_asked_cancel_keeps_confirm_removes(cx: &mut TestAppContext) {
    let (api, personal, ids) = boot(cx, "rev1067-r2", &["Acme"]);
    let acme = ids[0].clone();
    cx.update(|cx| {
        start_delete(&acme, cx);
        assert!(matches!(edit(cx), Edit::Deleting(ref i) if i.as_ref() == acme));
        set_edit(Edit::Idle, cx);
    });
    assert!(names(&api).contains(&"Acme".to_string()), "asking deletes nothing");
    cx.update(|cx| confirm_delete(&acme, cx)).unwrap();
    assert!(!names(&api).contains(&"Acme".to_string()), "confirm removes Acme");
    cx.update(|cx| {
        cx.global_mut::<super::super::state::Ui>().reload();
        assert_eq!(ui(cx).workspaces().len(), 1);
        start_delete(&personal, cx);
        assert!(matches!(edit(cx), Edit::Refused(..)), "the last workspace is refused");
        assert!(confirm_delete(&personal, cx).is_err());
    });
    assert_eq!(names(&api).len(), 1, "Personal stays");
}

/// R3: deleting the current workspace must not leave the kept current pointing at a deleted id.
#[gpui::test]
fn r3_deleting_the_current_workspace_moves_current(cx: &mut TestAppContext) {
    let (api, _personal, ids) = boot(cx, "rev1067-r3", &["Acme", "Beacon"]);
    workspace::keep_current(&api, &ids[0]).unwrap();
    cx.update(|cx| {
        start_delete(&ids[0], cx);
        confirm_delete(&ids[0], cx).unwrap();
    });
    let list = api.workspaces_list(None).unwrap();
    let kept = workspace::current_in(&api);
    let shown = workspace::shown(&list, kept.as_deref()).map(|i| list[i].id.clone());
    assert!(shown.is_some() && shown.as_deref() != Some(ids[0].as_str()), "the view falls back to a live workspace");
    assert_ne!(kept.as_deref(), Some(ids[0].as_str()), "OBSERVE: workspace.current still names the deleted id");
}

/// R4: rename trims, refuses blank and over-long names, keeps the old one on refusal.
#[gpui::test]
fn r4_rename_blank_long_duplicate(cx: &mut TestAppContext) {
    let (api, _p, ids) = boot(cx, "rev1067-r4", &["Acme", "Beacon"]);
    let acme = ids[0].clone();
    let try_name = |cx: &mut TestAppContext, s: String| {
        cx.update(|cx| {
            start_rename(&acme, cx);
            let Edit::Renaming(_, f) = edit(cx) else { panic!("renaming") };
            f.update(cx, |f, cx| f.set_text(s, cx));
            save_rename(&acme, cx)
        })
    };
    assert!(try_name(cx, "   ".into()).is_err(), "blank refused");
    assert!(try_name(cx, "x".repeat(121)).is_err(), "121 chars refused");
    assert!(names(&api).contains(&"Acme".to_string()), "old name kept");
    let e = try_name(cx, "".into()).unwrap_err();
    eprintln!("OBSERVE blank-name message: {e}");
    assert!(try_name(cx, "  Acme Two  ".into()).is_ok());
    assert!(names(&api).contains(&"Acme Two".to_string()), "trimmed");
    let dup = try_name(cx, "Beacon".into());
    eprintln!("OBSERVE duplicate rename: {dup:?}, names now {:?}", names(&api));
}

/// R5: Escape cancels the delete ask and the rename field.
#[gpui::test]
fn r5_escape_cancels(cx: &mut TestAppContext) {
    let (_api, _p, ids) = boot(cx, "rev1067-r5", &["Acme", "Beacon"]);
    let acme: &'static str = Box::leak(ids[0].clone().into_boxed_str());
    let (_v, cx) = cx.add_window_view(|_, _| View(acme));
    cx.update(|_, cx| start_delete(acme, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("ws-delete-ask").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    let delete_after_esc = cx.update(|_, cx| matches!(edit(cx), Edit::Deleting(_)));
    cx.update(|_, cx| start_rename(acme, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("ws-rename").is_some());
    let b = cx.debug_bounds("ws-rename").unwrap();
    cx.simulate_click(point(b.left() + px(20.), b.top() + px(24.)), Modifiers::none());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    let rename_after_esc = cx.debug_bounds("ws-rename").is_some();
    assert!(!delete_after_esc && !rename_after_esc, "Escape: delete ask still open={delete_after_esc}, rename still open={rename_after_esc}");
}

/// R6: at 604 and 720 wide the ask with a long name keeps its words left of the buttons, all inside the window.
#[gpui::test]
fn r6_ask_fits_at_604_and_720(cx: &mut TestAppContext) {
    let long = "A very long workspace name that goes on and on for quite a while to test wrapping";
    let (_api, _p, ids) = boot(cx, "rev1067-r6", &[long, "Beacon"]);
    let id: &'static str = Box::leak(ids[0].clone().into_boxed_str());
    let (_v, cx) = cx.add_window_view(|_, _| View(id));
    cx.update(|_, cx| start_delete(id, cx));
    for w in [604., 720.] {
        cx.simulate_resize(size(px(w), px(964.)));
        cx.run_until_parked();
        let ask = cx.debug_bounds("ws-delete-ask").expect("ask drawn");
        let line = cx.debug_bounds("ws-delete-line").unwrap();
        let cancel = cx.debug_bounds("ws-delete-cancel").unwrap();
        let yes = cx.debug_bounds("ws-delete-yes").unwrap();
        eprintln!("OBSERVE w={w} ask={ask:?} line={line:?} cancel={cancel:?} yes={yes:?}");
        assert!(yes.right() <= ask.right() && ask.right() <= px(w), "w={w}: Delete inside the card and window");
        assert!(line.right() <= cancel.left() && cancel.right() <= yes.left(), "w={w}: words, Cancel, Delete in a row");
        assert!(line.size.height > px(20.), "w={w}: the long ask wraps");
    }
}

/// R7: in the app, deleting the workspace the sidebar shows must not leave the sidebar on the deleted one.
#[gpui::test]
fn r7_sidebar_leaves_a_deleted_current_workspace(cx: &mut TestAppContext) {
    use nova_shell::{Chrome, Route};
    cx.executor().allow_parking();
    cx.update(nova_kit::theme::init);
    let booted = nova_data::testing::boot_temp("rev1067-r7");
    cx.update(|cx| nova_data::install(booted, cx));
    let api = cx.update(|cx| nova_data::api(cx).unwrap()).clone();
    let acme = api.workspaces_create("Acme".into(), "me".into()).unwrap().id;
    api.workspaces_create("Beacon".into(), "me".into()).unwrap();
    workspace::keep_current(&api, &acme).unwrap();
    let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("workspaces".into()), Chrome::Mac));
    vcx.simulate_resize(size(px(1404.), px(1000.)));
    vcx.run_until_parked();
    let before = vcx.update(|_, cx| nova.read(cx).model.workspace.clone());
    let acme2 = acme.clone();
    vcx.update(|w, cx| {
        start_delete(&acme2, cx);
        super::super::navigate(nova_shell::Route::SettingsPage(format!("workspaces/{acme2}").into()), w, cx);
    });
    vcx.run_until_parked();
    let b = vcx.debug_bounds("ws-delete-yes").expect("Delete drawn");
    vcx.simulate_click(b.center(), Modifiers::none());
    vcx.run_until_parked();
    assert!(!names(&api).contains(&"Acme".to_string()));
    let after = vcx.update(|_, cx| nova.read(cx).model.workspace.clone());
    eprintln!("OBSERVE sidebar header before={before} after={after}");
    assert_ne!(after.as_ref(), "Acme", "the sidebar still names the deleted workspace");
}

/// R8 (1050 fix): the buttons and the menu do what they say. Cancel closes the delete ask and the rename field, keeping
/// the name; the menu's Rename opens the field; Personal's menu has no Delete; leaving the page closes an open field.
#[gpui::test]
fn r8_cancel_buttons_and_menu_rename_act(cx: &mut TestAppContext) {
    use nova_shell::{Chrome, Route};
    let (api, personal, ids) = boot(cx, "rev1067-r8", &["Acme", "Beacon"]);
    let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("workspaces".into()), Chrome::Mac));
    vcx.simulate_resize(size(px(1404.), px(1000.)));
    vcx.run_until_parked();
    let click = |vcx: &mut VisualTestContext, sel: String| {
        let sel: &'static str = Box::leak(sel.into_boxed_str());
        let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
        vcx.simulate_click(b.center(), Modifiers::none());
        vcx.run_until_parked();
    };
    // Delete's Cancel.
    vcx.update(|w, cx| {
        start_delete(&ids[0], cx);
        super::super::navigate(Route::SettingsPage(format!("workspaces/{}", ids[0]).into()), w, cx);
    });
    vcx.run_until_parked();
    click(vcx, "ws-delete-cancel".into());
    assert!(vcx.debug_bounds("ws-delete-ask").is_none(), "Cancel closes the ask");
    assert!(names(&api).contains(&"Acme".to_string()), "Cancel deletes nothing");
    // The menu's Rename opens the field; Cancel closes it and keeps the name.
    click(vcx, format!("ws-more-{}", ids[0]));
    click(vcx, "ws-menu-ws-rename".into());
    assert!(vcx.debug_bounds("ws-rename").is_some(), "the menu's Rename opens the field");
    vcx.update(|_, cx| {
        let Edit::Renaming(_, f) = edit(cx) else { panic!("renaming") };
        f.update(cx, |f, cx| f.set_text("Changed", cx));
    });
    click(vcx, "ws-rename-cancel".into());
    assert!(vcx.debug_bounds("ws-rename").is_none(), "Cancel closes the field");
    assert!(names(&api).contains(&"Acme".to_string()), "Cancel keeps the old name");
    // Personal's menu says why instead of offering Delete.
    click(vcx, format!("ws-more-{personal}"));
    assert!(vcx.debug_bounds("ws-menu-ws-rename").is_some(), "Personal's menu is open");
    assert!(vcx.debug_bounds("ws-menu-ws-delete").is_none(), "no Delete on Personal");
    vcx.update(overlays::close);
    vcx.run_until_parked();
    // An open field does not survive leaving the page.
    vcx.update(|_, cx| start_rename(&ids[1], cx));
    vcx.run_until_parked();
    vcx.update(|w, cx| super::super::navigate(Route::SettingsPage("general".into()), w, cx));
    vcx.run_until_parked();
    vcx.update(|w, cx| super::super::navigate(Route::SettingsPage("workspaces".into()), w, cx));
    vcx.run_until_parked();
    assert!(vcx.debug_bounds("ws-rename").is_none(), "the field closed when the page was left");
}

/// R9 (1050 fix): renaming the current workspace shows the new name in the sidebar header at once; blank and long
/// names are refused in plain words.
#[gpui::test]
fn r9_rename_of_current_reaches_the_header_and_errors_are_plain(cx: &mut TestAppContext) {
    use nova_shell::{Chrome, Route};
    let (_api, _p, ids) = boot(cx, "rev1067-r9", &["Acme", "Beacon"]);
    workspace::keep_current(&_api, &ids[0]).unwrap();
    let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("workspaces".into()), Chrome::Mac));
    vcx.simulate_resize(size(px(1404.), px(1000.)));
    vcx.run_until_parked();
    assert_eq!(vcx.update(|_, cx| nova.read(cx).model.workspace.to_string()), "Acme");
    let set = |vcx: &mut VisualTestContext, s: &str| {
        let s = s.to_string();
        vcx.update(|_, cx| {
            let Edit::Renaming(_, f) = edit(cx) else { panic!("renaming") };
            f.update(cx, |f, cx| f.set_text(s, cx));
        });
    };
    vcx.update(|_, cx| start_rename(&ids[0], cx));
    vcx.run_until_parked();
    for (s, want) in [("   ", "Give the workspace a name."), (&"x".repeat(121)[..], "That name is too long. Keep it under 120 characters.")] {
        set(vcx, s);
        let e = vcx.update(|_, cx| save_rename(&ids[0], cx)).unwrap_err();
        assert_eq!(e, want);
    }
    set(vcx, "Acme Labs");
    let b = vcx.debug_bounds("ws-rename-save").expect("Save drawn");
    vcx.simulate_click(b.center(), Modifiers::none());
    vcx.run_until_parked();
    assert_eq!(vcx.update(|_, cx| nova.read(cx).model.workspace.to_string()), "Acme Labs", "the header has the new name");
}
