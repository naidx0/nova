//! Join a workspace with the code or the link someone sent: the row under New workspace in Settings, Workspaces. A
//! link's code admits through `workspace_join`; an invitation made for one person is accepted through the relay when
//! one is set, else on this computer. A refusal is said in a sentence and the sheet stays open.

use gpui::{App, Window};
use nova_data::sequence_core::workspaces::member_key;
use nova_kit::overlays::{self, Toast};

use super::real::ME;
use super::state::ui;

pub const TITLE: &str = "Join a workspace";
pub const HINT: &str = "The code or link they sent you";
pub const ACTION: &str = "Join";
pub const SHEET: &str = "ws-join-sheet";

/// The code in what was pasted: a link's part after its `#`, else the text itself.
pub fn code_of(text: &str) -> String {
    text.trim().rsplit('#').next().unwrap_or_default().trim().to_string()
}

/// The core's refusal (`{"code":..,"detail":..}`) as a sentence.
pub fn refusal(e: &str) -> String {
    let v: nova_data::serde_json::Value = crate::json_from_str(e).unwrap_or_default();
    match (v["code"].as_str().unwrap_or_default(), v["detail"].as_str().unwrap_or_default()) {
        ("no_such_invite", _) => "No invitation has that code. Check it and try again.".into(),
        ("invite_closed", "expired") => "That invitation has expired. Ask for a new one.".into(),
        ("invite_closed", "revoked") => "That invitation was cancelled. Ask for a new one.".into(),
        ("invite_closed", _) => "That invitation has already been used.".into(),
        ("already_member", _) => "You are already in that workspace.".into(),
        _ => nova_data::plain_error(e).0,
    }
}

/// What was joined: the workspace's id when it is one (an invitation can also be to one project folder), and its name.
#[derive(Clone, Debug, PartialEq)]
pub struct Joined {
    pub workspace: Option<String>,
    pub name: String,
}

/// Joins with the code in `text`. A link's code is tried first; a code no link has is tried as an invitation made for
/// one person.
pub fn join(text: &str, cx: &mut App) -> Result<Joined, String> {
    let code = code_of(text);
    if code.is_empty() {
        return Err("Paste the code or the link.".into());
    }
    let api = ui(cx).real.as_ref().map(|r| r.api.clone()).ok_or("The sample workspaces cannot be changed")?;
    let me = nova_data::seq_shell::Api::user_name();
    let key = match api.workspace_join(code.clone(), ME.into(), me.clone()) {
        Ok(m) => m.project,
        Err(e) if e.contains("no_such_invite") => {
            let accepted = match api.relay_url().ok().flatten() {
                Some(_) => api.members_accept_relay(code, ME.into(), Some(me), None),
                None => api.members_accept(code, ME.into(), Some(me), None),
            };
            accepted.map_err(|e| refusal(&e))?["member"]["project"].as_str().unwrap_or_default().to_string()
        }
        Err(e) => return Err(refusal(&e)),
    };
    let all = api.workspaces_list(None).unwrap_or_default();
    Ok(match all.into_iter().find(|w| member_key(&w.id) == key) {
        Some(w) => Joined { workspace: Some(w.id), name: w.name },
        None => Joined { workspace: None, name: key.replace('\\', "/").rsplit('/').next().unwrap_or(&key).to_string() },
    })
}

/// The sheet: one field and Join. On a yes the lists read the store again, the page opens the workspace and a toast
/// names it.
pub fn open_sheet(window: &mut Window, cx: &mut App) {
    let f = overlays::context::prompt(
        SHEET,
        TITLE,
        HINT,
        "",
        ACTION,
        |text, w, cx| {
            let j = join(text, cx)?;
            cx.global_mut::<super::state::Ui>().reload();
            crate::pages::foundations::workspace::reload_sidebar(w, cx);
            if let Some(ws) = &j.workspace {
                super::navigate(nova_shell::Route::SettingsPage(format!("workspaces/{ws}").into()), w, cx);
            }
            overlays::toast(Toast::done(format!("Joined {}", j.name)), cx);
            Ok(())
        },
        window,
        cx,
    );
    keep(f, cx);
}

/// The open sheet's field, kept for the page's tests; the app has no use for it.
#[cfg(test)]
struct Field(gpui::Entity<nova_kit::controls::TextField>);
#[cfg(test)]
impl gpui::Global for Field {}

#[cfg(test)]
fn keep(f: gpui::Entity<nova_kit::controls::TextField>, cx: &mut App) {
    cx.set_global(Field(f));
}

#[cfg(not(test))]
fn keep(_: gpui::Entity<nova_kit::controls::TextField>, _: &mut App) {}

#[cfg(test)]
pub fn field(cx: &App) -> Option<gpui::Entity<nova_kit::controls::TextField>> {
    cx.try_global::<Field>().map(|f| f.0.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use nova_data::sequence_core::members::{Role, JOIN_URL};
    use nova_shell::{Chrome, Route};

    #[test]
    fn the_code_is_read_from_a_link_or_as_typed() {
        assert_eq!(code_of(&format!("  {JOIN_URL}inv_abc123 ")), "inv_abc123");
        assert_eq!(code_of("inv_abc123\n"), "inv_abc123");
        assert_eq!(code_of("   "), "");
    }

    #[test]
    fn a_refusal_reads_as_a_sentence() {
        assert_eq!(refusal(r#"{"code":"no_such_invite"}"#), "No invitation has that code. Check it and try again.");
        assert_eq!(refusal(r#"{"code":"invite_closed","detail":"expired"}"#), "That invitation has expired. Ask for a new one.");
        assert_eq!(refusal(r#"{"code":"invite_closed","detail":"revoked"}"#), "That invitation was cancelled. Ask for a new one.");
        assert_eq!(refusal(r#"{"code":"invite_closed","detail":"closed"}"#), "That invitation has already been used.");
        assert_eq!(refusal(r#"{"code":"already_member","detail":"me"}"#), "You are already in that workspace.");
    }

    fn click(vcx: &mut VisualTestContext, sel: &'static str) {
        let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
        vcx.simulate_click(b.center(), Modifiers::none());
        vcx.run_until_parked();
    }

    /// Types `text` in the open sheet and presses Join.
    fn submit(vcx: &mut VisualTestContext, text: &str) {
        let f = vcx.update(|_, cx| field(cx).expect("the sheet's field"));
        vcx.update(|_, cx| f.update(cx, |f, cx| f.set_text(text.to_string(), cx)));
        click(vcx, "ws-join-sheet-ok");
    }

    fn toasts(vcx: &mut VisualTestContext) -> Vec<String> {
        vcx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts()).into_iter().map(|t| t.to_string()).collect()
    }

    /// The row under New workspace opens the sheet. A wrong code is refused in a sentence and joins nothing; a link
    /// joins its workspace as the link's role; an invitation made for one person is accepted by its code; a code
    /// used twice says so.
    #[gpui::test]
    fn a_link_or_an_invitation_code_joins_its_workspace(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("ws-join");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (theirs, link, other, invite) = {
            let s = api.store.lock().unwrap();
            let theirs = s.create_workspace("Theirs", "ana").unwrap().id;
            let link = s.workspace_invite_link(&theirs, "ana", Role::Viewer, 1).unwrap();
            let other = s.create_workspace("Other", "ana").unwrap().id;
            let invite = s.workspace_invite(&*nova_data::seq_shell::team::NET, &other, "ana", ME, Role::Member).unwrap();
            (theirs, link.url(), other, invite.code)
        };
        let mine = |api: &nova_data::seq_shell::Api, ws: &str| api.store.lock().unwrap().member(&member_key(ws), ME).unwrap().map(|m| m.role);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage("workspaces".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1000.)));
        vcx.run_until_parked();

        click(vcx, "ws-join");
        assert!(vcx.debug_bounds("ws-join-sheet-ok").is_some(), "the sheet opens");
        submit(vcx, "inv_nothing");
        assert!(toasts(vcx).iter().any(|t| t == "No invitation has that code. Check it and try again."), "{:?}", toasts(vcx));
        assert_eq!(mine(&api, &theirs), None, "a wrong code joins nothing");
        assert!(vcx.debug_bounds("ws-join-sheet-ok").is_some(), "and the sheet stays to try again");

        submit(vcx, &link);
        assert_eq!(mine(&api, &theirs), Some(Role::Viewer), "the link admits as its role");
        assert!(toasts(vcx).iter().any(|t| t == "Joined Theirs"), "{:?}", toasts(vcx));
        vcx.update(|_, cx| overlays::settle(cx));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("ws-join-sheet-ok").is_none(), "the sheet closes");
        assert!(vcx.debug_bounds(Box::leak(format!("ws-more-{theirs}").into_boxed_str())).is_some(), "the workspace is in the list");

        click(vcx, "ws-join");
        submit(vcx, &invite);
        assert_eq!(mine(&api, &other), Some(Role::Member), "an invitation for one person is accepted by its code");

        vcx.update(|_, cx| overlays::settle(cx));
        click(vcx, "ws-join");
        submit(vcx, &link);
        let said = toasts(vcx);
        assert!(said.iter().any(|t| t == "That invitation has already been used." || t == "You are already in that workspace."), "a used link says so: {said:?}");
    }
}
