//! Share a thread (docs/share-thread-plan.md, S1): "Add people" on any thread, a coding thread included. One sheet: the
//! peer-chats notice until this person accepts it, how the people's prompts run on this person's agents (Ask, Auto or
//! Skip; Ask is the default, because a shared coding thread's agent edits this person's worktree), and the friends and
//! teammates who can be invited. Inviting makes the thread a chat (`n<id>`, the thread untouched), hosts it here with
//! the thread's folder, adds the thread's own agent as the chat's agent, and sends the invitation: they are in the
//! moment they accept. Nothing is hosted until the first invitation goes.

use gpui::{div, App, AppContext, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::peers::{self, Invited, Member, People, Person};
use nova_data::sequence_core::approval::Mode;
use nova_data::sequence_core::group::{AgentOrigin, ChatMember};
use nova_kit::controls::{dialog, fade_listener, hover_mix, hover_state, mix, Button, Segmented};
use nova_kit::overlays::{Overlay, Toast};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{radius, sp_4};
use nova_kit::{u, ActiveTheme};

/// The sheet's overlay id and size.
pub const SHEET: &str = "share-thread";
const SHEET_W: f32 = 420.0;
const SHEET_TOP: f32 = 96.0;
const ROW_H: f32 = 36.0;
/// The thread menu's row and the sheet's title.
pub const ADD_PEOPLE: &str = "Add people";
/// What the sheet says when every friend and teammate is in or invited.
pub const NO_ONE: &str = "Everyone you know is here";

/// The modes a person's prompts can run with, in the order the segmented control shows them, with the line each says.
pub const MODES: [(Mode, &str, &str); 3] = [
    (Mode::Ask, "Ask", "Each of their prompts waits for your yes on every change."),
    (Mode::Auto, "Auto", nova_data::sequence_core::approval::AUTO_ASKS),
    (Mode::Skip, "Skip", "Everything runs, except what stays denied for another computer's run."),
];

/// The mode the sheet opens on: the most private one that still works.
pub const DEFAULT_MODE: Mode = Mode::Ask;

/// The sheet's state: which thread, how prompts will run, and the last thing that went wrong.
pub struct Share {
    pub thread: i64,
    pub mode: Mode,
    pub error: Option<SharedString>,
    people: People,
    members: Vec<Member>,
    invited: Vec<Invited>,
    /// A reference scene's sheet: whether the notice was accepted, and the people it lists, with no node behind it.
    staged: Option<(bool, People)>,
}

impl Share {
    fn new(thread: i64) -> Self {
        Share { thread, mode: DEFAULT_MODE, error: None, people: People::default(), members: Vec::new(), invited: Vec::new(), staged: None }
    }

    /// Reads who can be invited now, and who is in or invited already (empty before the first invitation hosts it).
    pub fn refresh(&mut self, cx: &App) {
        if self.staged.is_some() {
            return;
        }
        let Some(p) = nova_data::peers(cx) else { return };
        self.people = peers::people(&p);
        let chat = chat_id(self.thread);
        self.members = peers::member_rows(&p, &chat);
        self.invited = peers::invited(&p, &chat);
    }

    /// Whether the peer-chats notice is accepted: the node runs (a scene says so itself).
    fn accepted(&self, cx: &App) -> bool {
        self.staged.as_ref().map_or_else(|| nova_data::peers(cx).is_some(), |(accepted, _)| *accepted)
    }

    /// The people the sheet offers: friends, then teammates, who are neither in nor invited.
    pub fn candidates(&self) -> Vec<Person> {
        super::invite::candidates(&self.people, &self.members, &self.invited)
    }
}

/// The chat a thread becomes: `n<id>`.
pub fn chat_id(thread: i64) -> String {
    nova_data::sequence_core::groupchat::chat_id_of(thread)
}

/// The folder the thread's agents work in on this computer: its own worktree, else its project (never sent anywhere).
fn folder_of(t: &nova_data::sequence_core::store::Thread) -> Option<String> {
    t.worktree
        .as_ref()
        .map(|w| w.path.clone())
        .filter(|p| !p.is_empty())
        .or_else(|| t.project.clone().filter(|p| !p.is_empty()))
}

/// Makes thread `thread` a chat hosted on this computer, with the folder its agents run in, and its own agent in it:
/// the chat's id. Safe to repeat.
pub fn host(thread: i64, cx: &App) -> Result<String, String> {
    let api = nova_data::api(cx).ok_or("no data")?;
    let p = nova_data::peers(cx).ok_or("the peer-chats notice is not accepted yet")?;
    let (chat, folder) = {
        let s = api.store.lock().map_err(|_| "the store is busy")?;
        let chat = s.ensure_thread_chat(thread).map_err(|e| e.to_string())?;
        let t = s.thread(thread).map_err(|e| e.to_string())?.ok_or("no such thread")?;
        // The thread's own agent is the chat's agent, so a member can call on it. A member's run thread (kind
        // `member`) is never shared on its own.
        if t.kind == "member" {
            return Err("a run inside a chat is shared through its chat".into());
        }
        if !t.agent.is_empty() && !s.chat_members(&chat).map_err(|e| e.to_string())?.iter().any(|m| m.agent.as_deref() == Some(t.agent.as_str())) {
            let name = crate::pages::foundations::model_menu::agent_label(&t.agent);
            let me = ChatMember::agent(&t.agent, &name, &t.agent, AgentOrigin::AddedBy { by: "me".into() });
            s.add_chat_member(&chat, &me).map_err(|e| e.to_string())?;
        }
        (chat, folder_of(&t))
    };
    nova_data::seq_shell::peers::commands::peer_host(&api, &p, chat.clone(), None, folder, None)?;
    Ok(chat)
}

/// Invites `key` into thread `thread`'s chat with `mode` for their prompts, hosting it first: the chat's id.
pub fn invite(thread: i64, key: &str, mode: Mode, cx: &App) -> Result<String, String> {
    let chat = host(thread, cx)?;
    let api = nova_data::api(cx).ok_or("no data")?;
    let p = nova_data::peers(cx).ok_or("the peer-chats notice is not accepted yet")?;
    peers::invite_as(&api, &p, &chat, key, Some(mode))?;
    Ok(chat)
}

/// Opens the sheet for thread `thread`.
pub fn open(thread: i64, window: &mut Window, cx: &mut App) -> Entity<Share> {
    open_with(thread, None, window, cx)
}

/// The sheet of a reference scene: the notice (`accepted` false) or the sample `people`, with no node behind it.
pub fn open_staged(thread: i64, accepted: bool, people: People, window: &mut Window, cx: &mut App) -> Entity<Share> {
    open_with(thread, Some((accepted, people.clone())), window, cx)
}

fn open_with(thread: i64, staged: Option<(bool, People)>, window: &mut Window, cx: &mut App) -> Entity<Share> {
    let state = cx.new(|_| {
        let mut s = Share::new(thread);
        if let Some((_, people)) = &staged {
            s.people = people.clone();
        }
        s.staged = staged;
        s
    });
    state.update(cx, |s, cx| s.refresh(cx));
    let st = state.clone();
    let sheet = Overlay::sheet(SHEET, SHEET_TOP, SHEET_W, move |window, cx| body(&st, window, cx));
    nova_kit::overlays::open(sheet, window, cx);
    state
}

fn body(state: &Entity<Share>, window: &mut Window, cx: &mut App) -> gpui::AnyElement {
    let t = cx.theme().clone();
    let title = {
        let thread = state.read(cx).thread;
        nova_data::api(cx)
            .and_then(|a| a.store.lock().ok().and_then(|s| s.thread(thread).ok().flatten()))
            .map(|t| t.title)
            .unwrap_or_default()
    };
    // The one pop-up shell: the title, the thread's name under it when it has one (the `share-subtitle`), the x.
    let line: Option<SharedString> = (!title.is_empty()).then(|| title.into());
    let shell = move |col: gpui::Div, cx: &App| dialog::shell("share", ADD_PEOPLE, line, col.pb(u(dialog::PAD)), div(), cx);
    let mut col = dialog::body();

    if !state.read(cx).accepted(cx) {
        // Until the notice is accepted nothing of peer chats runs: no key, no socket.
        let st = state.clone();
        let accept = Button::decision("share-accept", "Accept", true).on_click(move |_, window, cx| {
            match nova_data::accept_peers(cx) {
                Ok(_) => st.update(cx, |s, cx| {
                    s.error = None;
                    s.refresh(cx);
                }),
                Err(e) => st.update(cx, |s, _| s.error = Some(e.into())),
            }
            window.refresh();
        });
        col = col
            .child(
                div()
                    .debug_selector(|| "share-notice".into())
                    .child(label(nova_data::seq_shell::peers::RISK_NOTICE, Role::SECONDARY, t.text2).whitespace_normal()),
            )
            .child(nova_kit::controls::card::decision_row_named("share-accept-row", [("share-accept".into(), accept)]));
        return shell(error_line(col, state, cx), cx).into_any_element();
    }

    // How their prompts run.
    let (mode, picked) = {
        let s = state.read(cx);
        (s.mode, MODES.iter().position(|(m, _, _)| *m == s.mode).unwrap_or(0))
    };
    let st = state.clone();
    let seg = Segmented::view("share-mode", MODES.iter().map(|(_, l, _)| *l), picked).on_change(move |i, window, cx| {
        st.update(cx, |s, _| s.mode = MODES[i].0);
        window.refresh();
    });
    let line = MODES.iter().find(|(m, _, _)| *m == mode).map(|(_, _, l)| *l).unwrap_or_default();
    col = col
        .child(label("Their prompts", Role::SECONDARY, t.text2).debug_selector(|| "share-mode-label".into()))
        .child(div().debug_selector(|| "share-mode".into()).child(seg))
        .child(label(line, Role::CAPTION, t.text3).whitespace_normal().debug_selector(|| "share-mode-line".into()));

    // Who.
    let list = state.read(cx).candidates();
    let mut rows = div().flex().flex_col();
    if list.is_empty() {
        rows = rows.child(div().h(u(ROW_H)).flex().items_center().px(u(sp_4)).child(label(NO_ONE, Role::BODY, t.text3)));
    }
    for (i, person) in list.into_iter().enumerate() {
        let id = gpui::ElementId::Name(format!("share-person-{i}").into());
        let hs = hover_state(id.clone(), window, cx);
        let h = hover_mix(&hs, window, cx);
        let (st, key, name) = (state.clone(), person.key.clone(), person.name.clone());
        rows = rows.child(
            div()
                .id(id)
                .debug_selector(move || format!("share-person-{i}"))
                .h(u(ROW_H))
                .px(u(sp_4))
                .flex()
                .items_center()
                .gap(u(sp_4))
                .rounded(u(radius::ROW))
                .bg(mix(gpui::transparent_black(), t.hover, h))
                .cursor_pointer()
                .on_hover(fade_listener(hs))
                .on_click(move |_, window, cx| {
                    let (thread, mode) = {
                        let s = st.read(cx);
                        (s.thread, s.mode)
                    };
                    match invite(thread, &key, mode, cx) {
                        Ok(_) => {
                            st.update(cx, |s, cx| {
                                s.error = None;
                                s.refresh(cx);
                            });
                            nova_kit::overlays::toast(Toast::done(super::invite::sent(&name)), cx);
                        }
                        Err(e) => st.update(cx, |s, _| s.error = Some(e.into())),
                    }
                    window.refresh();
                })
                .child(nova_kit::overlays::menu::lead(
                    &nova_kit::overlays::Lead::Avatar(super::add::initials(&person.name).into(), crate::people::fill(&person.key)),
                    18.,
                    t.text2,
                    &t,
                ))
                .child(div().flex_1().min_w_0().child(label(person.name.clone(), Role::BODY, t.text1)))
                .child(label(if person.online { "Online" } else { "Offline" }, Role::CAPTION, t.text3)),
        );
    }
    col = col.child(rows);
    shell(error_line(col, state, cx), cx).into_any_element()
}

/// The last failure, one quiet line under the sheet's content.
fn error_line(col: gpui::Div, state: &Entity<Share>, cx: &App) -> gpui::Div {
    match state.read(cx).error.clone() {
        Some(e) => col.child(div().debug_selector(|| "share-error".into()).child(label(e, Role::CAPTION, cx.theme().text3).whitespace_normal())),
        None => col,
    }
}

// S4: the owner manages the people of a shared thread from the thread's own member list.

/// The person menu's overlay id.
pub const PERSON_MENU: &str = "share-person-menu";
/// The person menu's rows.
pub const THEIR_PROMPTS: &str = "Their prompts";
pub const EARLIER: &str = "Sees earlier messages";
pub const MAKE_ADMIN: &str = "Make admin";
pub const NOT_ADMIN: &str = "Remove as admin";
pub const MAKE_OWNER: &str = "Make owner";

/// The people of thread `thread`'s chat other than this person, in join order: empty while the thread is not shared.
pub fn shared_people(thread: i64, cx: &App) -> Vec<Member> {
    let Some(p) = nova_data::peers(cx) else { return Vec::new() };
    peers::member_rows(&p, &chat_id(thread)).into_iter().filter(|m| m.kind == "person" && !m.me).collect()
}

/// Whether this person owns thread `thread`'s chat: only the owner changes a person's mode and history, appoints
/// admins and hands the chat over (the roster checks it again on every machine).
pub fn owns(thread: i64, cx: &App) -> bool {
    nova_data::peers(cx).is_some_and(|p| peers::member_rows(&p, &chat_id(thread)).iter().any(|m| m.me && m.role == "owner"))
}

/// One roster change on thread `thread`'s chat; a refusal is a toast with the reason.
fn change(thread: i64, cx: &mut App, f: impl FnOnce(&nova_data::seq_shell::peers::commands::Peers, &str) -> Result<(), String>) {
    let Some(p) = nova_data::peers(cx) else { return };
    if let Err(e) = f(&p, &chat_id(thread)) {
        nova_kit::overlays::toast(Toast::error(nova_data::plain_error(&e).0), cx);
    }
}

/// What the owner can do to person `m` of a shared thread: how their prompts run (Ask, Auto or Skip, the current one
/// checked), whether they see the messages from before they joined, admin or not, hand the chat to them, remove them.
/// An admin (not the owner) can only remove; anyone else gets nothing.
pub fn person_entries(thread: i64, m: &Member, owner: bool, admin: bool) -> Vec<nova_kit::overlays::MenuEntry> {
    use nova_kit::overlays::{Lead, MenuEntry, MenuItem};
    let mut out = Vec::new();
    if owner {
        out.push(MenuEntry::Label(THEIR_PROMPTS.into()));
        let current = if m.mode.is_empty() { "ask" } else { m.mode.as_str() };
        for (mode, word, _) in MODES {
            let key = mode_word(mode);
            let id = m.id.clone();
            let lead = Lead::Icon(if current == key { "check" } else { crate::pages::foundations::composer::access_icon(mode) });
            out.push(MenuEntry::Item(MenuItem::new(format!("person-mode-{key}"), lead, word).on_select(move |_, cx| change(thread, cx, |p, c| peers::set_mode(p, c, &id, key)))));
        }
        out.push(MenuEntry::Divider);
        let (id, on) = (m.id.clone(), m.history);
        out.push(MenuEntry::Item(
            MenuItem::new("person-history", Lead::Icon(if on { "check" } else { "eye" }), EARLIER).on_select(move |_, cx| change(thread, cx, |p, c| peers::set_history(p, c, &id, !on))),
        ));
        let (id, is_admin) = (m.id.clone(), m.role == "admin");
        out.push(MenuEntry::Item(
            MenuItem::new("person-admin", Lead::Icon("shield-check"), if is_admin { NOT_ADMIN } else { MAKE_ADMIN }).on_select(move |_, cx| change(thread, cx, |p, c| peers::set_admin(p, c, &id, !is_admin))),
        ));
        let id = m.id.clone();
        out.push(MenuEntry::Item(MenuItem::new("person-owner", Lead::Icon("user-check"), MAKE_OWNER).on_select(move |_, cx| change(thread, cx, |p, c| peers::transfer(p, c, &id)))));
    }
    if (owner || admin) && m.role != "owner" {
        if !out.is_empty() {
            out.push(MenuEntry::Divider);
        }
        let id = m.id.clone();
        out.push(MenuEntry::Item(
            MenuItem::new("person-remove", Lead::Icon("trash"), format!("Remove {}", m.name)).on_select(move |_, cx| change(thread, cx, |p, c| peers::remove_member(p, c, &id))),
        ));
    }
    out
}

/// The wire word of a mode (`peers::set_mode` takes it).
pub fn mode_word(mode: Mode) -> &'static str {
    match mode {
        Mode::Auto => "auto",
        Mode::Skip => "skip",
        _ => "ask",
    }
}
