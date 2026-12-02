//! Devices' Mailbox: "Keep messages while you're away", the person's own mailbox on their own free Cloudflare account
//! (`deploy/mailbox`). Turning it on opens the template's page, whose Deploy button puts the Worker on their account;
//! the address it shows is pasted here and checked (`peer_mailbox_set`). On, its line is the address; off wipes it.
//! The scenes draw it off, `devices/mailbox_setup` with the address field open and `devices/mailbox_on` on.

use gpui::{div, App, AppContext, Div, Entity, Global, IntoElement, ParentElement, SharedString, Styled};
use nova_data::peers::Mailbox;
use nova_data::AppEvent;
use nova_kit::controls::{field_well, Button, ButtonKind, TextField, Toggle};
use nova_kit::overlays::{self, Toast};
use nova_kit::typeface::Role;
use nova_kit::{u, ActiveTheme};

use super::ui::{open_section, row};
use super::where_::sel;

pub(super) const HEAD: &str = "Mailbox";
pub(super) const KEEP: &str = "Keep messages while you're away";
const PASTE: &str = "Paste its address";
const TURN_ON: &str = "Turn on";
const FIELD_W: f32 = 360.;
const FIELD_H: f32 = 28.;

/// The address field while setting up, and what follows `peers://mailbox`.
struct Mail {
    setup: bool,
    field: Option<Entity<TextField>>,
    _follow: Option<Entity<Follow>>,
}

struct Follow;

impl Global for Mail {}

fn mail(cx: &mut App) -> &mut Mail {
    if !cx.has_global::<Mail>() {
        let follow = nova_data::bus(cx).map(|bus| {
            cx.new(|cx| {
                cx.subscribe(&bus, |_, _, ev: &AppEvent, cx| {
                    if ev.topic == "peers://mailbox" {
                        cx.refresh_windows();
                    }
                })
                .detach();
                Follow
            })
        });
        cx.set_global(Mail { setup: false, field: None, _follow: follow });
    }
    cx.global_mut::<Mail>()
}

/// How it stands: the person's in the app, a sample in the scenes.
fn now(arg: &str, cx: &App) -> Mailbox {
    match nova_data::peers(cx) {
        Some(p) => nova_data::peers::mailbox(&p),
        None if arg == "mailbox_on" => Mailbox { url: Some("mailbox.jordan.workers.dev".into()), state: "on".into(), error: None, linked: true },
        None => Mailbox { state: "off".into(), ..Default::default() },
    }
}

/// The address without its scheme: what the person recognizes from Cloudflare's page.
fn host(url: &str) -> String {
    url.split_once("://").map_or(url, |(_, h)| h).trim_end_matches('/').to_string()
}

/// The line under the row: the address once on; a plain word while it is checked or cannot be used.
pub(super) fn line(m: &Mailbox) -> (Option<String>, bool) {
    match (m.state.as_str(), m.error.as_deref()) {
        ("checking", _) => (Some("Checking".into()), false),
        ("error", Some("not_owner")) => (Some("Someone else's mailbox".into()), true),
        ("error", _) => (Some("Can't reach it".into()), true),
        ("on", _) if !m.linked && m.error.is_some() => (Some("Can't reach it".into()), true),
        ("on", _) => (m.url.as_deref().map(host), false),
        _ => (None, false),
    }
}

fn toggle(on: bool, cx: &mut App) {
    let peers = nova_data::peers(cx);
    if on {
        mail(cx).setup = true;
        // One press: the template's page, its Deploy button first.
        if peers.is_some() {
            cx.open_url(nova_data::seq_shell::peers::mailbox::TEMPLATE);
        }
    } else {
        mail(cx).setup = false;
        if let Some(p) = peers.filter(|p| nova_data::peers::mailbox(p).url.is_some()) {
            if let Err(e) = nova_data::peers::set_mailbox(&p, None) {
                overlays::toast(Toast::error("Could not turn it off").detail(e), cx);
            }
        }
    }
    cx.refresh_windows();
}

fn turn_on(cx: &mut App) {
    let Some(field) = mail(cx).field.clone() else { return };
    let text = field.read(cx).text().trim().to_string();
    let Some(p) = nova_data::peers(cx) else { return };
    match nova_data::peers::set_mailbox(&p, Some(&text)) {
        Ok(_) => {
            let m = mail(cx);
            (m.setup, m.field) = (false, None);
        }
        Err(e) => overlays::toast(Toast::error("Not a mailbox address").detail(e), cx),
    }
    cx.refresh_windows();
}

/// The section under the computers: one row and its switch; the address field below it while setting up.
pub(super) fn section(arg: &str, cx: &mut App) -> Div {
    let m = now(arg, cx);
    if nova_data::peers(cx).is_none() && arg == "mailbox_setup" {
        mail(cx).setup = true;
    }
    let on = m.url.is_some();
    let setup = mail(cx).setup && !on;
    let t = cx.theme().clone();
    let switch = Toggle::new("mailbox-switch", on || setup).on_change(|on, _, cx| toggle(on, cx));
    let mut r = row("mailbox", KEEP).flush();
    let (words, bad) = line(&m);
    if let Some(w) = words {
        r = if bad { r.sub_lead(w, t.warn) } else { r.sub(w) };
    }
    let mut card = open_section(HEAD, None, cx).child(sel("mailbox".into(), r.right(sel("mailbox-switch".into(), switch)).last(!setup)));
    if setup {
        let field = match mail(cx).field.clone() {
            Some(f) => f,
            None => {
                let f = cx.new(|cx| TextField::new(PASTE.to_string(), Role::BODY, cx));
                mail(cx).field = Some(f.clone());
                f
            }
        };
        // As wide as an address needs, and narrower in a narrow card, so Turn on stays inside it.
        let well = field_well(&t).w_full().max_w(u(FIELD_W)).min_w_0().h(u(FIELD_H)).px(u(nova_kit::units::sp_4)).child(field);
        let go = Button::setting("mailbox-turn-on", TURN_ON, ButtonKind::Primary).on_click(|_, _, cx| turn_on(cx));
        let r = row("mailbox-address", SharedString::default()).flush().title_el(sel("mailbox-field".into(), div().w_full().min_w_0().child(well))).right(sel("mailbox-turn-on".into(), go)).last(true);
        card = card.child(r.into_any_element());
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, Modifiers, Render, TestAppContext, VisualTestContext, Window};
    use nova_data::seq_shell::peers::commands::{Peers, PeersApp};
    use nova_data::seq_shell::peers::machine::{Machine, NetFactory};
    use nova_data::seq_shell::peers::mailbox::MemPost;
    use nova_data::seq_shell::peers::net::{MemNetwork, Net};
    use nova_data::seq_shell::peers::store::PeerDb;
    use nova_data::seq_shell::peers::testing::MemVault;
    use std::sync::Arc;

    struct Page;

    impl Render for Page {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().relative().child(super::super::where_::devices("", window, cx)).child(overlays::layer(cx))
        }
    }

    #[test]
    fn the_line_is_the_address_once_on_and_a_plain_word_otherwise() {
        let m = |state: &str, url: Option<&str>, error: Option<&str>, linked: bool| Mailbox { url: url.map(String::from), state: state.into(), error: error.map(String::from), linked };
        assert_eq!(line(&m("off", None, None, false)), (None, false), "off says nothing");
        assert_eq!(line(&m("checking", Some("https://box.test"), None, false)), (Some("Checking".into()), false));
        assert_eq!(line(&m("on", Some("https://box.test/"), None, true)), (Some("box.test".into()), false));
        assert_eq!(line(&m("on", Some("https://box.test"), Some("offline"), false)), (Some("Can't reach it".into()), true));
        assert_eq!(line(&m("error", Some("https://box.test"), Some("not_owner"), false)), (Some("Someone else's mailbox".into()), true));
        assert_eq!(line(&m("error", Some("https://box.test"), Some("offline"), false)), (Some("Can't reach it".into()), true));
    }

    /// On the person's data, with a fake mailbox: the switch opens the address field; Turn on checks the pasted
    /// address (`Checking`), the mailbox takes this computer's list and the row says its address; off wipes it there.
    #[gpui::test]
    fn the_switch_and_a_pasted_address_turn_the_mailbox_on_and_off(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("settings-devices-mailbox");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let now = nova_data::now_ms();
        let net = MemNetwork::new();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        let mut m = Machine::with_db(PeerDb::memory().unwrap(), &MemVault::default(), "Ana", f, now).unwrap();
        m.acknowledge(now).unwrap();
        let post = MemPost::default();
        m.set_mailboxes(Box::new(post.client()));
        let me = m.key();
        let home: Peers = Arc::new(PeersApp::on(m));
        assert!(api.live.get().unwrap().peers.set(home.clone()).is_ok());
        let (_view, cx) = cx.add_window_view(|_, _| Page);
        cx.run_until_parked();
        let click = |id: &'static str, cx: &mut VisualTestContext| {
            let b = cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} is drawn"));
            cx.simulate_click(b.center(), Modifiers::none());
            cx.run_until_parked();
        };
        assert!(cx.debug_bounds("mailbox").is_some() && cx.debug_bounds("mailbox-field").is_none(), "off: the row alone");
        click("mailbox-switch", cx);
        assert!(cx.debug_bounds("mailbox-field").is_some(), "the switch opens the address field");
        let field = cx.update(|_, cx| mail(cx).field.clone()).expect("the field");
        cx.update(|_, cx| field.update(cx, |f, cx| f.set_text(" https://box.test ", cx)));
        click("mailbox-turn-on", cx);
        assert!(cx.debug_bounds("mailbox-field").is_none(), "the field closes");
        assert_eq!(nova_data::peers::mailbox(&home).state, "checking");
        let pump = |cx: &mut VisualTestContext| {
            for _ in 0..3 {
                home.with(|m| m.pump(nova_data::now_ms())).unwrap();
            }
            cx.update(|w, _| w.refresh());
            cx.run_until_parked();
        };
        pump(cx);
        let on = nova_data::peers::mailbox(&home);
        assert_eq!((on.state.as_str(), on.url.as_deref()), ("on", Some("https://box.test")));
        assert!(post.has_list("https://box.test", &me), "the mailbox has this computer's signed list");
        assert_eq!(line(&on), (Some("box.test".into()), false));
        click("mailbox-switch", cx);
        assert_eq!(nova_data::peers::mailbox(&home).state, "off");
        assert!(!post.has_list("https://box.test", &me), "off wipes it there");
    }
}
