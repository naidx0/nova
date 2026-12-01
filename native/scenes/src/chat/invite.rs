//! Inviting a friend or teammate into a shared chat, from its Contacts page: who can still be invited, the menu that
//! invites them, and the people invited and not in yet with their two actions (send again, cancel). The invitation
//! travels over the friends link (`invite_to_chat`); they are in the moment they accept. Only the computer that hosts
//! the chat knows who is still invited, so a member's Contacts lists none.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{div, prelude::*, AnyElement, Context, Div, Entity, SharedString, Window};
use nova_data::peers::{self, Invited, Member, People, Person};
use nova_kit::controls::{Button, ButtonKind};
use nova_kit::overlays::{self, menu::Lead, MenuEntry, MenuItem, Placement, Rect, Toast};
use nova_kit::typeface::{label, Role};
use nova_kit::u;
use nova_shell::Route;

use super::peer::PeerView;

/// The button over the Contacts list.
pub const ADD: &str = "Add people";
/// The Add people menu's id; a row is `{MENU}-p{n}`.
pub const MENU: &str = "peer-add";
pub const MENU_W: f32 = 260.;
/// The menu's one line when every friend and teammate is in the chat or invited.
pub const NO_ONE: &str = "Everyone you know is here";
/// The menu's way to People, where a friend is added with a code.
pub const ADD_FRIEND: &str = "Add a friend";
/// The menu's guest link: someone outside your friends and team joins at once, and their prompts wait for you.
pub const GUEST_LINK: &str = "Copy guest link";
pub const GUEST_COPIED: &str = "Guest link copied. It lets one person in for 24 hours; their prompts wait for your OK.";
pub const AGAIN: &str = "Send again";
pub const CANCEL: &str = "Cancel invite";
/// The invited row's menu is this wide.
const ROW_MENU_W: f32 = 200.;

static STAGED: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The Add people button's anchor per chat. The page builds its view again on every pass of the window, so the
    /// anchor is kept here: the rect one pass measured is there for the next.
    static SLOTS: std::cell::RefCell<std::collections::HashMap<String, overlays::AnchorSlot>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// The Add people button's anchor in chat `chat_id`.
pub(super) fn slot_for(chat_id: &str) -> overlays::AnchorSlot {
    SLOTS.with(|m| m.borrow_mut().entry(chat_id.to_string()).or_default().clone())
}

/// The scene opens the Add people menu once its button has been drawn.
pub fn stage(open: bool) {
    STAGED.store(open, Ordering::Relaxed);
}

/// Friends, then teammates, who are neither in the chat nor invited: one row per machine key.
pub fn candidates(people: &People, members: &[Member], invited: &[Invited]) -> Vec<Person> {
    let mut out: Vec<Person> = Vec::new();
    for p in people.friends.iter().chain(&people.teammates) {
        let taken = p.key.is_empty() || members.iter().any(|m| m.key == p.key) || invited.iter().any(|i| i.key == p.key) || out.iter().any(|o| o.key == p.key);
        if !taken {
            out.push(p.clone());
        }
    }
    out
}

/// What an invited row says under the name.
pub fn waiting_line(at: i64, now: i64) -> String {
    match peers::age(at, now).as_str() {
        "now" => "Invited just now".into(),
        age => format!("Invited {age} ago"),
    }
}

/// What the toast says once an invitation is sent.
pub fn sent(name: &str) -> String {
    format!("Invited {name}")
}

/// What the toast says once an invitation is taken back.
pub fn cancelled(name: &str) -> String {
    format!("{name} is no longer invited")
}

impl PeerView {
    /// The friends and teammates the menu draws from: the sample's, else the node's as they are now.
    fn people(&self, cx: &gpui::App) -> People {
        self.sample_people.clone().or_else(|| Self::node(cx).map(|p| peers::people(&p))).unwrap_or_default()
    }

    /// The Add people menu's rows: each person who can be invited with whether they are online, or the one line that
    /// says nobody is left, then the way to add a friend.
    pub fn add_entries(&self, v: &Entity<PeerView>, cx: &gpui::App) -> Vec<MenuEntry> {
        let open = candidates(&self.people(cx), &self.members, &self.invited);
        let mut rows: Vec<MenuEntry> = open
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let (v, key, name) = (v.clone(), p.key.clone(), p.name.clone());
                MenuEntry::Item(
                    MenuItem::new(format!("p{i}"), Lead::Avatar(super::add::initials(&p.name).into(), crate::people::fill(&p.key)), p.name.clone())
                        .hint(if p.online { "Online" } else { "Offline" })
                        .on_select(move |_, cx| v.update(cx, |v, cx| v.invite(&key, &name, cx))),
                )
            })
            .collect();
        if rows.is_empty() {
            rows.push(MenuEntry::Label(NO_ONE.into()));
        }
        rows.push(MenuEntry::Divider);
        rows.push(MenuEntry::Item(MenuItem::new("friend", Lead::Icon("plus"), ADD_FRIEND).on_select(|w, cx| crate::pages::settings::navigate(Route::SettingsPage("people".into()), w, cx))));
        let v = v.clone();
        rows.push(MenuEntry::Item(MenuItem::new("guest", Lead::Icon("link"), GUEST_LINK).on_select(move |_, cx| v.update(cx, |v, cx| v.copy_guest_link(cx)))));
        rows
    }

    pub fn open_add(&mut self, anchor: Rect, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.add_entries(&cx.entity(), cx);
        overlays::open_menu(MENU, anchor, Placement::MENU, MENU_W, rows, None, None, window, cx);
    }

    /// The scene's menu, opened once the button has a rect.
    pub(super) fn open_staged_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !STAGED.load(Ordering::Relaxed) {
            return;
        }
        let Some(anchor) = self.add_slot.rect(cx) else { return };
        if STAGED.swap(false, Ordering::Relaxed) {
            let me = cx.entity();
            window.defer(cx, move |window, cx| me.update(cx, |v, cx| v.open_add(anchor, window, cx)));
        }
    }

    /// Make a guest link into this chat and copy it; a refusal (no right to bring people in, the risk notice not
    /// acknowledged) is the toast instead.
    pub fn copy_guest_link(&mut self, cx: &mut Context<Self>) {
        let (Some(api), Some(p)) = (nova_data::api(cx), Self::node(cx)) else { return };
        match peers::guest_link(&api, &p, &self.chat_id) {
            Ok(code) => {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(code.link));
                overlays::toast(Toast::done(GUEST_COPIED), cx);
            }
            Err(e) => overlays::toast(Toast::error(nova_data::plain_error(&e).0), cx),
        }
    }

    /// Invite `key` into this chat, or send a waiting invitation again; the list re-reads and a toast says so. A
    /// refusal (not a friend, no right to bring people in, the host is away) is the toast instead.
    pub fn invite(&mut self, key: &str, name: &str, cx: &mut Context<Self>) {
        let (Some(api), Some(p)) = (nova_data::api(cx), Self::node(cx)) else { return };
        match peers::invite(&api, &p, &self.chat_id, key) {
            Ok(()) => {
                self.refresh(cx);
                overlays::toast(Toast::done(sent(name)), cx);
            }
            Err(e) => overlays::toast(Toast::error(nova_data::plain_error(&e).0), cx),
        }
        cx.notify();
    }

    /// Take a waiting invitation back.
    pub fn cancel_invite(&mut self, key: &str, name: &str, cx: &mut Context<Self>) {
        let Some(p) = Self::node(cx) else { return };
        match peers::cancel_invite(&p, &self.chat_id, key) {
            Ok(_) => {
                self.refresh(cx);
                overlays::toast(Toast::done(cancelled(name)), cx);
            }
            Err(e) => overlays::toast(Toast::error(nova_data::plain_error(&e).0), cx),
        }
        cx.notify();
    }

    /// An invited row's menu.
    pub fn invited_entries(inv: &Invited, v: &Entity<PeerView>) -> Vec<MenuEntry> {
        let (again, cancel) = (v.clone(), v.clone());
        let (k1, n1, k2, n2) = (inv.key.clone(), inv.name.clone(), inv.key.clone(), inv.name.clone());
        vec![
            MenuEntry::Item(MenuItem::new("again", Lead::Icon("refresh"), AGAIN).on_select(move |_, cx| again.update(cx, |v, cx| v.invite(&k1, &n1, cx)))),
            MenuEntry::Item(MenuItem::new("cancel", Lead::Icon("x"), CANCEL).on_select(move |_, cx| cancel.update(cx, |v, cx| v.cancel_invite(&k2, &n2, cx)))),
        ]
    }

    /// The button that opens the Add people menu, with the menu's anchor under it.
    pub(super) fn add_button(&mut self, cx: &mut Context<Self>) -> Div {
        let (slot, v) = (self.add_slot.clone(), cx.entity());
        div().relative().flex_none().debug_selector(|| "peer-add".into()).child(self.add_slot.probe()).child(Button::setting("peer-add", ADD, ButtonKind::Secondary).on_click(move |_, w, cx| {
            let Some(rect) = slot.rect(cx) else { return };
            v.update(cx, |v, cx| v.open_add(rect, w, cx));
        }))
    }

    /// The people invited and not in yet, under the roster: the name, how long ago, and a menu at the right.
    pub(super) fn invited_rows(&mut self, t: &nova_kit::Theme, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = nova_data::now_ms();
        let invited = self.invited.clone();
        invited
            .iter()
            .enumerate()
            .map(|(i, inv)| {
                let slot = self.anchor_for(&format!("invited:{}", inv.key));
                let (at, v, row) = (slot.clone(), cx.entity(), inv.clone());
                let more = div().relative().flex_none().debug_selector(move || format!("peer-invited-more-{i}")).child(slot.probe()).child(
                    Button::icon_only(gpui::ElementId::Name(format!("peer-invited-more-{i}").into()), "dots").on_click(move |_, w, cx| {
                        let Some(rect) = at.rect(cx) else { return };
                        overlays::open_menu(format!("peer-invited-menu-{i}"), rect, Placement::MENU, ROW_MENU_W, Self::invited_entries(&row, &v), None, None, w, cx);
                    }),
                );
                div()
                    .debug_selector(move || format!("peer-invited-{i}"))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(u(10.))
                    .child(div().opacity(0.6).child(self.face(None, &inv.name, 1000 + i, t)))
                    // One line, as Contacts' rows are: the name, then how long the invite has waited on the right.
                    .child(label(inv.name.clone(), Role::ROW, t.text2).flex_1().min_w_0().text_ellipsis().debug_selector(move || format!("peer-invited-name-{i}")))
                    .child(label(SharedString::from(waiting_line(inv.at, now)), Role::META, t.text3).flex_none().debug_selector(move || format!("peer-invited-line-{i}")))
                    .child(more)
                    .into_any_element()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(key: &str, name: &str) -> Person {
        Person { key: key.into(), name: name.into(), online: false, status: String::new(), fingerprint: String::new() }
    }

    /// The menu offers a person once: not someone in the chat, not someone already invited, not a keyless row, and a
    /// friend who is also a teammate is one row.
    #[test]
    fn the_menu_offers_only_people_who_are_not_here_and_not_invited() {
        let people = People { friends: vec![person("k-ana", "Ana"), person("k-bo", "Bo"), person("k-cy", "Cy"), person("", "No key")], teammates: vec![person("k-cy", "Cy"), person("k-di", "Di")] };
        let members = vec![Member { id: "ana".into(), name: "Ana".into(), kind: "person".into(), key: "k-ana".into(), ..Default::default() }];
        let invited = vec![Invited { name: "Bo".into(), key: "k-bo".into(), at: 0 }];
        let names: Vec<String> = candidates(&people, &members, &invited).into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Cy", "Di"]);
        assert!(candidates(&People::default(), &members, &invited).is_empty());
    }

    #[test]
    fn an_invited_row_says_how_long_ago() {
        assert_eq!(waiting_line(1_000, 1_000), "Invited just now");
        assert_eq!(waiting_line(0, 5 * 60_000), "Invited 5m ago");
        assert_eq!(waiting_line(0, 3 * 3_600_000), "Invited 3h ago");
    }
}
