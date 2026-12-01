//! 617's one Add: a sheet with two ways to link. Link a computer takes the other computer's code, or the
//! `sequence://join/` link it shares (`Code::parse` reads both), or shows this computer's code instead. Link a server
//! can link over SSH to a host or alias, with quick picks parsed from ~/.ssh/config; the manual install line stays
//! below as the fallback. The laptop's pairing yes is still the person's decision.

use std::cell::Cell;
use std::sync::Arc;

use gpui::{div, prelude::FluentBuilder, App, AppContext, Div, Focusable, InteractiveElement, IntoElement, ParentElement, Styled, Window};
use nova_kit::controls::card as kcard;
use nova_kit::controls::{choice_pill, dialog, pill_host, shimmer_text, Button, ButtonKind, TextField, CHOICE_GAP};
use nova_kit::overlays::{self, Overlay, Toast};
use nova_kit::typeface::{label, mono, styled, Role};
use nova_kit::units::{sp_2, sp_5, sp_6};
use nova_kit::{u, ActiveTheme};

use super::where_::{act, consent, link_over_ssh, node_base, pairing, sel, server_line, Action, SshLink, SAMPLE_CODE};

pub(super) const SHEET: &str = "devices-add-sheet";
pub const TITLE: &str = "Add a computer";
/// The two ways, in the order the sheet draws them: the tile's handle, its icon, its name.
pub const ADDS: [(&str, &str, &str); 2] = [("devices-add-computer", "link", "Link a computer"), ("add-server", "server", "Link a server")];
pub const JOIN_HINT: &str = "Code or sequence://join link";
pub const SHOW_MINE: &str = "Show my code instead";
/// What linking a computer means, in the sheet that asks for the yes.
pub const LINK_MEANS: &str = "Linked computers can run Pilots on each other, on your plan.";
pub const HOST_HINT: &str = "Host or alias";
pub const LINK_SSH: &str = "Link over SSH";
const SAMPLE_SSH_HOSTS: [&str; 2] = ["build-box", "studio"];

thread_local! {
    /// The sheet shows Link a server (else Link a computer).
    static SERVER: Cell<bool> = const { Cell::new(false) };
}

/// The code field, kept with the pairing state so a typed code outlives a redraw.
fn field(cx: &mut App) -> gpui::Entity<TextField> {
    if let Some(f) = pairing(cx).field.clone() {
        return f;
    }
    let f = cx.new(|cx| TextField::new(JOIN_HINT, Role::BODY, cx));
    pairing(cx).field = Some(f.clone());
    f
}


/// The host field, kept with the pairing state so a typed host outlives a redraw.
fn host_field(cx: &mut App) -> gpui::Entity<TextField> {
    if let Some(f) = pairing(cx).ssh_field.clone() {
        return f;
    }
    let f = cx.new(|cx| TextField::new(HOST_HINT, Role::BODY, cx));
    pairing(cx).ssh_field = Some(f.clone());
    f
}

/// Opens the sheet on Link a computer, or on Link a server (which makes its code at once on the person's data).
pub(super) fn open(server: bool, window: &mut Window, cx: &mut App) {
    SERVER.with(|s| s.set(false));
    let f = field(cx);
    f.update(cx, |f, _| f.on_submit(|_, w, cx| connect(w, cx)));
    let hf = host_field(cx);
    hf.update(cx, |f, _| {
        f.on_submit(|text, _, cx| link_over_ssh(text.to_string(), cx));
        f.on_change(|_, _, cx| {
            if pairing(cx).ssh != SshLink::Working {
                pairing(cx).ssh = SshLink::Idle;
            }
            cx.refresh_windows();
        });
    });
    if server {
        if !matches!(pairing(cx).ssh, SshLink::Working) {
            pairing(cx).ssh = SshLink::Idle;
        }
        if let Some(api) = nova_data::api(cx) {
            if pairing(cx).ssh_hosts.is_none() {
                pairing(cx).ssh_hosts = Some(api.devices_ssh_hosts().unwrap_or_default());
            }
        }
    }
    // Over the Settings sheet, not in its place: closing it returns to Devices as it was.
    overlays::open_over(Overlay::sheet(SHEET, 110., 480., |w, cx| card(w, cx).into_any_element()), window, cx);
    if server {
        pick(true, cx);
        window.focus(&hf.focus_handle(cx), cx);
    } else {
        window.focus(&f.focus_handle(cx), cx);
    }
}

/// A tile's press: the server tile makes a device code for the line unless one is shown already.
fn pick(server: bool, cx: &mut App) {
    SERVER.with(|s| s.set(server));
    if let (true, Some(api)) = (server, nova_data::api(cx)) {
        let shown = pairing(cx).code.as_ref().is_some_and(|c| c.expires_at > nova_data::now_ms()) && pairing(cx).server;
        if !shown {
            act(&api, Action::AddServer, cx);
        }
    }
    cx.refresh_windows();
}

/// Connect: the typed code or link previews that computer (`people::join`, 805); the sheet gives way to the preview.
fn connect(window: &mut Window, cx: &mut App) {
    let code = field(cx).read(cx).text().trim().to_string();
    match (code.is_empty(), nova_data::peers(cx)) {
        (true, _) => overlays::toast(Toast::error("Type the code they sent you."), cx),
        (_, Some(p)) => {
            overlays::close(window, cx);
            super::people::join(p, code, true, window, cx);
        }
        _ => overlays::toast(Toast::error("Accept the peer chats notice first"), cx),
    }
}

/// The server line, broken at the pipe so no flag is cut in half; its handle carries the whole line.
fn line_strip(text: String, cx: &App) -> Div {
    let t = cx.theme();
    let (get, run) = text.split_once(" | ").unwrap_or((&text, ""));
    let part = |s: String| styled(Role { mono: true, ..Role::SECONDARY }, t.text1).min_w_0().w_full().whitespace_normal().line_height(gpui::relative(1.5)).child(s);
    let drawn = text.clone();
    div()
        .debug_selector(move || format!("devices-add-line:{drawn}"))
        .w_full()
        .px(u(sp_6))
        .py(u(sp_5))
        .rounded(u(nova_kit::units::radius::CARD))
        .bg(t.fill)
        .flex()
        .flex_col()
        .child(part(format!("{get} |")))
        .child(part(run.to_string()))
}

/// The host quick picks, omitted whole when ssh_config has no usable aliases. Picking one only fills the field; the
/// person still presses Link over SSH.
fn host_picks(hosts: &[String], window: &mut Window, cx: &mut App) -> Option<Div> {
    if hosts.is_empty() {
        return None;
    }
    let pills: Vec<_> = hosts
        .iter()
        .enumerate()
        .map(|(i, host)| {
            let field = host_field(cx);
            let host = host.clone();
            let id = format!("devices-ssh-host-{i}");
            choice_pill(
                id.clone(),
                None,
                host.clone(),
                false,
                move |_, cx| {
                    field.update(cx, |f, cx| f.set_text(host.clone(), cx));
                    pairing(cx).ssh = SshLink::Idle;
                    cx.refresh_windows();
                },
                window,
                cx,
            )
            .into_any_element()
        })
        .collect();
    Some(sel("devices-ssh-hosts".into(), div().flex().flex_wrap().gap(u(CHOICE_GAP)).children(pills)))
}

/// The server ask this SSH link brought in, drawn inside the modal sheet because the page under it cannot be pressed.
fn ssh_waiting(api: &Arc<nova_data::Api>, cx: &mut App) -> Option<nova_data::seq_shell::peers::devices::DeviceJoin> {
    if pairing(cx).ssh != SshLink::Working {
        return None;
    }
    let before = pairing(cx).ssh_before.clone();
    super::where_::device_list(api, cx).waiting.into_iter().find(|w| !before.contains(&w.request))
}

/// The pairing ask while SSH waits on the laptop's yes: who asks and the number the backend will match before it
/// answers the server side.
fn ssh_pairing(waiting: &nova_data::seq_shell::peers::devices::DeviceJoin, cx: &App) -> Div {
    let t = cx.theme();
    div()
        .debug_selector(|| format!("devices-ssh-pairing:{}", waiting.name))
        .child(kcard::title_detail(
            label(format!("{} asks to link", waiting.name), Role::SECONDARY, t.text1),
            Some(mono(waiting.pair_number.clone(), 13., t.text2)),
        ))
}

/// Inline link progress, success or the one concise error, in the sheet rather than a toast the person may miss.
fn ssh_status(window: &mut Window, cx: &mut App) -> Option<Div> {
    let t = cx.theme().clone();
    match pairing(cx).ssh.clone() {
        SshLink::Idle => None,
        SshLink::Working => Some(
            div()
                .debug_selector(|| "devices-ssh-status:working".into())
                .child(shimmer_text("Linking over SSH\u{2026}", Role::SECONDARY, t.text2, t.text1, true, window, cx)),
        ),
        SshLink::Done => Some(
            div()
                .debug_selector(|| "devices-ssh-status:done".into())
                .flex()
                .items_center()
                .gap(u(sp_2))
                .child(nova_kit::icons::icon("check", 12., t.ok))
                .child(label("Linked over SSH", Role::SECONDARY, t.text2)),
        ),
        SshLink::Failed(e) => Some(
            div()
                .debug_selector(|| "devices-ssh-status:error".into())
                .flex()
                .items_center()
                .gap(u(sp_2))
                .child(nova_kit::icons::icon("x", 12., t.bad_text))
                .child(label(e, Role::SECONDARY, t.bad_text)),
        ),
    }
}

/// The manual install fallback immediately under the SSH decision: the whole line, then its Copy button.
fn manual_fallback(line: String, cx: &mut App) -> Div {
    let copy_line = line.clone();
    let copy = Button::setting("devices-add-copy-go", "Copy line", ButtonKind::Secondary).on_click(move |_, w, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_line.clone()));
        overlays::toast(Toast::done("Line copied".to_string()), cx);
        overlays::close(w, cx);
    });
    div()
        .debug_selector(|| "devices-add-manual".into())
        .flex()
        .flex_col()
        .gap(u(sp_2))
        .child(line_strip(line, cx))
        .child(div().flex().justify_end().child(sel("devices-add-copy".into(), copy)))
}

/// Before the peer-chats notice is accepted on this computer the sheet asks for that yes and nothing else: what
/// linking a computer means, then the notice itself, word for word (the yes is recorded against those words and turns
/// peer chats on for the person's chats too). Accept starts linking and the sheet goes on to its two ways, with no
/// trip back to the page.
fn notice_card(api: Arc<nova_data::Api>, cx: &mut App) -> Div {
    let t = cx.theme();
    let means = label(LINK_MEANS, Role::BODY, t.text1).whitespace_normal().debug_selector(|| format!("devices-add-means:{LINK_MEANS}"));
    let words = label(format!("Linking turns on peer chats. {}", nova_data::seq_shell::peers::RISK_NOTICE), Role::SECONDARY, t.text2).whitespace_normal();
    let accept = Button::decision("devices-add-accept-go", "Accept", true).on_click(move |_, w, cx| {
        act(&api, Action::Accept, cx);
        let f = field(cx);
        w.focus(&f.focus_handle(cx), cx);
        w.refresh();
    });
    let cancel = Button::decision("devices-add-cancel", "Cancel", false).on_click(|_, w, cx| overlays::close(w, cx));
    let foot = kcard::decision_row_named("devices-add-foot", [("devices-add-accept".to_string(), accept), ("devices-add-cancel".to_string(), cancel)]);
    let body = dialog::body().child(means).child(sel("devices-add-notice".into(), words));
    dialog::shell("devices-add", TITLE, None, body, div().flex_none().p(u(dialog::PAD)).child(foot), cx).debug_selector(|| "devices-add-card".into())
}

fn card(window: &mut Window, cx: &mut App) -> Div {
    let server = SERVER.with(|s| s.get());
    let api = nova_data::api(cx);
    if let Some(api) = api.clone().filter(|api| !consent(api, cx)) {
        return notice_card(api, cx);
    }
    let tiles = ADDS.iter().enumerate().map(|(i, &(id, glyph, name))| {
        let on = server == (i == 1);
        let lead = nova_kit::icons::icon(glyph, 16., cx.theme().text1).into_any_element();
        sel(id.to_string(), choice_pill(id, Some(lead), name, on, move |_, cx| pick(i == 1, cx), window, cx)).into_any_element()
    });
    let tiles: Vec<_> = tiles.collect();
    let mut body = dialog::body().child(div().flex().flex_wrap().gap(u(CHOICE_GAP)).children(tiles));
    let cancel = Button::decision("devices-add-cancel", "Cancel", false);
    let foot = match server {
        false => {
            let f = field(cx);
            body = body.child(sel("pair-code-field".into(), pill_host(&f, None, false, cx)));
            let mine = Button::quiet_text("add-device-go", SHOW_MINE).when_some(api.clone(), |b, api| {
                b.on_click(move |_, w, cx| {
                    overlays::close(w, cx);
                    act(&api, Action::Add, cx);
                    w.refresh();
                })
            });
            body = body.child(sel("add-device".into(), mine));
            let go = Button::decision("pair-code-connect-go", "Connect", true).when(api.is_some(), |b| b.on_click(|_, w, cx| connect(w, cx)));
            kcard::decision_row_named("devices-add-foot", [("pair-code-connect".to_string(), go), ("devices-add-cancel".to_string(), cancel.on_click(|_, w, cx| overlays::close(w, cx)))])
        }
        true => {
            let hf = host_field(cx);
            body = body.child(sel("devices-ssh-host-field".into(), pill_host(&hf, None, false, cx)));
            let hosts = match &api {
                Some(_) => pairing(cx).ssh_hosts.clone().unwrap_or_default(),
                None => SAMPLE_SSH_HOSTS.map(str::to_string).to_vec(),
            };
            body = body.children(host_picks(&hosts, window, cx));
            let waiting = api.as_ref().and_then(|api| ssh_waiting(api, cx));
            if let Some(w) = &waiting {
                body = body.child(ssh_pairing(w, cx));
            } else {
                body = body.children(ssh_status(window, cx));
            }
            let code = match &api {
                Some(_) => pairing(cx).code.clone().filter(|_| pairing(cx).server).map(|c| c.code),
                None => Some(SAMPLE_CODE.to_string()),
            };
            let line = code.map(|c| server_line(&node_base(), &c));
            let host = hf.read(cx).text().trim().to_string();
            let working = pairing(cx).ssh == SshLink::Working;
            let go = Button::decision("devices-ssh-link-go", LINK_SSH, true);
            let go = if host.is_empty() || working {
                go.disabled()
            } else {
                let host = host.clone();
                go.on_click(move |_, _, cx| link_over_ssh(host.clone(), cx))
            };
            // Cancel here takes the server's code back: nothing waits for a line the person did not take.
            let cancel = cancel.when_some(api.clone(), |b, api| {
                b.on_click(move |_, w, cx| {
                    overlays::close(w, cx);
                    act(&api, Action::CancelPair, cx);
                    w.refresh();
                })
            });
            let row = if let Some(w) = waiting {
                let (yes, no) = (w.request.clone(), w.request.clone());
                let allow = Button::decision("devices-ssh-allow", "Allow", true).when_some(api.clone(), |b, api| {
                    b.on_click(move |_, _, cx| act(&api, Action::Answer(yes.clone(), true), cx))
                });
                let decline = Button::decision("devices-ssh-decline", "Decline", false).when_some(api.clone(), |b, api| {
                    b.on_click(move |_, _, cx| act(&api, Action::Answer(no.clone(), false), cx))
                });
                kcard::decision_row_named("devices-add-foot", [("devices-ssh-approve".to_string(), allow), ("devices-ssh-refuse".to_string(), decline)])
            } else {
                kcard::decision_row_named("devices-add-foot", [("devices-ssh-link".to_string(), go), ("devices-add-cancel".to_string(), cancel)])
            };
            div().flex().flex_col().gap(u(dialog::ROW_GAP)).child(row).children(line.map(|l| manual_fallback(l, cx)))
        }
    };
    // The one pop-up shell: its title, the x, the body and the decision row at its inset.
    dialog::shell("devices-add", TITLE, None, body, div().flex_none().p(u(dialog::PAD)).child(foot), cx).debug_selector(|| "devices-add-card".into())
}
