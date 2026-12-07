//! Team: who is in the workspace, what each is there (their role), and, only for an admin, Invite and a role menu (Admin,
//! Member, Remove, which asks once on the row). Reads the
//! store's `workspace_overview` (the roster the machine holds, no network); the sample draws three members. A workspace
//! shared with friends adds its people from the shared chain, the friends to invite with each invite's state, or, on a
//! computer that joined it, where it is hosted and Leave. Every sentence is `ws_sentence`'s.

use gpui::{div, App, AppContext, Div, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::sequence_core::members::{NotSent, Role};
use nova_data::sequence_core::workspaces::member_key;
use nova_kit::controls::{pill_host_h, pill_tag, select_hover, Button, ButtonKind, TextField};
use nova_kit::overlays::menu::{Lead, MenuEntry, MenuItem};
use nova_kit::overlays::{self, Toast};
use nova_kit::typeface::{label, Role as Type};
use nova_kit::{u, ActiveTheme};

use nova_data::seq_shell::peers::ws_invites::{ws_sentence, WS_SHARED_NOTICE};

use super::real::ME;
use super::state::ui;
use super::ui::{column, meta, row, open_section};

/// One member as the page draws them.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub role: String,
    pub agents: usize,
    /// In the shared chain only (a friend's computer): its machine key, which Remove takes.
    pub key: Option<String>,
}

/// A friend in Invite a friend: their machine key and name, and this workspace's last invite to them (id, state).
#[derive(Clone, Debug, PartialEq)]
pub struct Friend {
    pub key: String,
    pub name: String,
    pub invite: Option<(String, String)>,
}

/// How a workspace is shared with friends.
#[derive(Clone, Debug, PartialEq)]
pub enum Sharing {
    /// This computer shares it, or can: the friends to invite. `shared` is false until the first invite.
    Here { shared: bool, friends: Vec<Friend> },
    /// Another computer hosts it (its person's name); `leaving` until that computer confirms.
    Joined { host: String, leaving: bool },
}

/// What the page shows of one workspace.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub id: String,
    /// The workspace's name, as the ask before Remove or Leave says it.
    pub name: String,
    pub my_role: String,
    pub can_admin: bool,
    pub members: Vec<Member>,
    /// Personal: only the person's, never shared.
    pub personal: bool,
    /// A relay is set, so an invite by name or email can leave this computer.
    pub relay: bool,
    pub sharing: Option<Sharing>,
}

/// A role as Team says it: Owner, Admin, or Member for every other (a viewer and technical staff included), so the
/// page names three roles and no more.
fn role_word(raw: &str) -> String {
    match raw {
        "owner" => "Owner",
        "admin" => "Admin",
        _ => "Member",
    }
    .into()
}

/// The sample: Ana owns it, the person is an admin, Cy is a member.
pub fn sample() -> View {
    let m = |id: &str, name: &str, role: &str, agents| Member { id: id.into(), name: name.into(), role: role.into(), agents, key: None };
    View {
        id: "sample".into(),
        name: "Harbor".into(),
        my_role: "Admin".into(),
        can_admin: true,
        members: vec![m("ana", "Ana Ruiz", "Owner", 2), m(ME, "You", "Admin", 1), m("cy", "Cy Okafor", "Member", 0)],
        personal: false,
        relay: false,
        sharing: None,
    }
}

/// The roster of workspace `ws` as `person` sees it; the store's reason when they are not in it.
pub fn read(store: &nova_data::sequence_core::Store, ws: &str, person: &str) -> Result<View, String> {
    let o = store.workspace_overview(ws, person).map_err(|e| e.to_string())?;
    let personal = store.workspace(ws).ok().flatten().is_some_and(|w| w.personal);
    Ok(View {
        id: ws.to_string(),
        name: o.workspace.name.clone(),
        my_role: role_word(o.my_role.as_str()),
        can_admin: o.can_admin,
        members: o.members.iter().map(|m| Member { id: m.member_id.clone(), name: m.name.clone(), role: role_word(m.role.as_str()), agents: m.agents.len(), key: None }).collect(),
        personal,
        relay: false,
        sharing: None,
    })
}

/// How many people Team lists for workspace `ws`: its members and the shared chain's. The switcher's head says it;
/// `None` off the person's data or when the workspace cannot be read.
pub fn members_now(ws: &str, cx: &mut App) -> Option<usize> {
    let api = nova_data::api(cx)?;
    let mut v = read(&*api.store.lock().ok()?, ws, ME).ok()?;
    shared(&api, ws, &mut v, cx);
    Some(v.members.len())
}

/// Who is in a workspace of `n` people, in a word: "Just you" (as its row in the switcher says Personal), else
/// "3 members".
pub fn members_words(n: usize) -> String {
    match n {
        0 | 1 => "Just you".to_string(),
        n => format!("{n} members"),
    }
}

/// A member's name as the page shows it: the person is their own name (the store keeps them as "me").
fn shown_name(m: &Member) -> String {
    match m.id == ME {
        true => crate::pages::home::platform::me().0.to_string(),
        false => m.name.clone(),
    }
}

/// One member on their own, under "Team", which goes back to the list: their runs in full, their tokens and what
/// waits for approval over Usage's window, and the Pilots they share.
fn person_page(m: &Member, r: &nova_data::sequence_core::workspace_metrics::MetricsRow, window: &mut Window, cx: &mut App) -> Div {
    use super::metrics::{runs_words, waiting_words, WINDOW_WORDS};
    let mut rows = vec![
        row("team-person-runs", "Runs").flush().right(meta(runs_words(r), cx)),
        row("team-person-tokens", "Tokens").flush().right(meta(super::real::tokens_word(r.tokens.max(0) as u64), cx)),
    ];
    if r.approvals_held > 0 {
        rows.push(row("team-person-held", "Waiting for approval").flush().right(pill_tag(waiting_words(r.approvals_held), None, cx)));
    }
    if let Some(s) = shared_words(m.agents) {
        rows.push(row("team-person-pilots", "Pilots").flush().right(meta(s, cx)));
    }
    let n = rows.len();
    let mut sec = open_section(WINDOW_WORDS, None, cx).debug_selector(|| "team-person".into());
    for (i, line) in rows.into_iter().enumerate() {
        sec = sec.child(line.last(i + 1 == n));
    }
    let back = |w: &mut Window, cx: &mut App| {
        state(cx).person = None;
        w.refresh();
    };
    super::ui::crumb_column_by("Team", shown_name(m), "team-person-back", back, window, cx).child(super::ui::lead(sec))
}

/// A name another computer wrote (the shared chain's), as the page shows it.
fn clean(raw: &str, key: &str) -> String {
    let short: String = key.chars().take(8).collect();
    nova_data::seq_shell::peers::views::clean_name(raw, &short, 32)
}

/// How workspace `ws` is shared, from the shared chain and this computer's invites: `None` for Personal and while
/// peer chats are off. The chain's people other than this computer join `v.members`.
fn shared(api: &nova_data::Api, ws: &str, v: &mut View, cx: &mut App) -> Option<Sharing> {
    let w = api.store.lock().ok()?.workspace(ws).ok()??;
    let p = nova_data::peers(cx).filter(|p| p.running())?;
    if w.personal {
        return None;
    }
    let friends = nova_data::peers::friends(&p);
    let name_of = |key: &str, raw: &str| friends.iter().find(|f| f.key == key).map(|f| f.name.clone()).unwrap_or_else(|| clean(raw, key));
    let chain = match w.team {
        Some(_) => api.ws_people(ws.into()).unwrap_or_default(),
        None => nova_data::serde_json::Value::Null,
    };
    let me = p.with(|m| Ok(m.key().to_hex())).unwrap_or_default();
    let people = chain["people"].as_array().cloned().unwrap_or_default();
    add_chain_people(&mut v.members, &people, &me, name_of);
    if w.joined {
        // Here the chain says what this person is, not the local row this computer made when it joined.
        let mine = people.iter().find(|q| q["key"] == me.as_str()).and_then(|q| q["role"].as_str()).unwrap_or("member");
        v.my_role = role_word(mine);
        v.can_admin = false;
        v.members.iter_mut().filter(|m| m.id == ME).for_each(|m| m.role = role_word(mine));
        let host = chain["host"].as_str().unwrap_or_default();
        let raw = people.iter().find(|q| q["key"] == host).and_then(|q| q["name"].as_str()).unwrap_or_default();
        return Some(Sharing::Joined { host: name_of(host, raw), leaving: chain["leaving"] == true });
    }
    let invites = api.ws_invites().unwrap_or_default();
    let sent: Vec<_> = invites["sent"].as_array().into_iter().flatten().filter(|i| w.team.as_deref().is_some_and(|t| i["team"] == t)).collect();
    let rows = friends.iter().filter(|f| invitable(&v.members, &f.key)).map(|f| {
        let last = sent.iter().rev().find(|i| i["to"] == f.key.as_str());
        let invite = last.map(|i| (i["id"].as_str().unwrap_or_default().to_string(), i["state"].as_str().unwrap_or_default().to_string()));
        Friend { key: f.key.clone(), name: f.name.clone(), invite }
    });
    Some(Sharing::Here { shared: w.team.is_some(), friends: rows.filter(|f| f.invite.as_ref().is_none_or(|(_, s)| s != "joined")).collect() })
}

/// The shared chain's people other than this computer (`me`) join `members`, once each: a key already there, as a
/// local row or an earlier chain entry, adds nothing.
fn add_chain_people(members: &mut Vec<Member>, people: &[nova_data::serde_json::Value], me: &str, name_of: impl Fn(&str, &str) -> String) {
    for q in people.iter().filter(|q| q["key"] != me) {
        let key = q["key"].as_str().unwrap_or_default();
        if !invitable(members, key) {
            continue;
        }
        let role = role_word(q["role"].as_str().unwrap_or("member"));
        members.push(Member { id: key.into(), name: name_of(key, q["name"].as_str().unwrap_or_default()), role, agents: 0, key: Some(key.into()) });
    }
}

/// Whether the person with machine key `key` is no member yet: a friend gets an invite row only then.
fn invitable(members: &[Member], key: &str) -> bool {
    !members.iter().any(|m| m.id == key || m.key.as_deref() == Some(key))
}

/// What a failed press says: each failure the core is expected to give in a plain sentence of its own, anything else
/// as the app says any error.
fn plain(e: &str) -> String {
    let said = match e {
        "consent_needed" => "Peer chats are off on this computer.",
        "not a machine key" => "That computer could not be found.",
        "no such workspace here" | "no such workspace" => "This workspace is no longer on this computer.",
        "only the computer that shared the workspace invites to it" | "only the computer that shared the workspace changes a role" | "another computer hosts this workspace" => {
            "This workspace is hosted on another computer."
        }
        "this workspace is not shared that way" => "This workspace is no longer shared this way.",
        "this workspace is not shared" => "Nobody has been invited to this workspace yet.",
        "this workspace cannot be shared" => "This workspace is Personal or shared already.",
        "only a friend can be invited" => "They are no longer your friend.",
        "already in the workspace" => "They are already in this workspace.",
        "too many open invites" => "Too many invites are waiting. Withdraw one, then invite again.",
        "no such invite" => "That invite is no longer here.",
        "only a member who does not host it leaves a workspace" => "This computer hosts this workspace, so it stays.",
        "not in the workspace" => "They are no longer in this workspace.",
        "the store is unavailable" => "This computer's data could not be opened. Try again.",
        e if e.starts_with("the saved workspace invites do not read") => "This computer's saved invites could not be read, so nothing was changed.",
        e if e.starts_with("not connected yet") => "Peer chats are not running on this computer.",
        e => return nova_data::plain_error(e).0,
    };
    said.into()
}

/// The line the team's owner reads for a teammate still behind the team's move to another of their computers.
pub fn behind_words(name: &str) -> String {
    format!("{name} hasn't caught up with this team. Send a new code.")
}

/// The person's team and its people still behind its last move, once that move's hand-over has ended: its name and
/// them, `None` when nobody is.
fn behind(cx: &mut App) -> Option<(String, Vec<nova_data::peers::Behind>)> {
    if let Some(staged) = TEAM.with(|t| t.borrow_mut().take()) {
        state(cx).team = Some(staged);
    }
    let (view, now) = match nova_data::api(cx) {
        Some(api) => (api.team_view().ok().flatten()?, nova_data::seq_shell::peers::commands::now_ms()),
        None => state(cx).team.clone()?,
    };
    let people = nova_data::peers::behind_in(&view, now);
    let name = view["name"].as_str().unwrap_or_default();
    (!people.is_empty()).then(|| (clean(name, view["id"].as_str().unwrap_or_default()), people))
}

/// A new team code for a teammate behind, with their role: redeemed, it brings them the team as it is now.
fn do_new_code(b: &nova_data::peers::Behind, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return sample_act(format!("team code {}", b.role), cx) };
    match api.team_invite(b.role.clone()) {
        Ok(made) => {
            let code = made["code"].as_str().unwrap_or_default().to_string();
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(code));
            overlays::toast(Toast::done("Code copied").detail(format!("Send it to {}.", b.name)), cx);
        }
        Err(e) => bad("Could not make a code", plain(&e), cx),
    }
}

/// The team's section: one line for each teammate behind, and New code beside it.
fn behind_el(team: &str, people: &[nova_data::peers::Behind], cx: &App) -> Div {
    let mut sec = open_section(team.to_string(), None, cx).debug_selector(|| "team-behind".into());
    for (i, b) in people.iter().enumerate() {
        let who = b.clone();
        let code = div().debug_selector(move || format!("team-behind-code-{i}")).flex_none().child(
            Button::setting(gpui::ElementId::Name(format!("team-behind-code-btn-{i}").into()), "New code", ButtonKind::Secondary).on_click(move |_, _, cx| do_new_code(&who, cx)),
        );
        sec = sec.child(entry(format!("team-behind-{i}"), None, behind_words(&b.name), Some(code), cx));
    }
    sec
}

/// Team on Personal: why nobody is invited to it, and what to do instead (its button is New workspace).
pub const PERSONAL: &str = "Personal is only yours. To work with others, make a workspace.";

/// A member's line for the agents they share in the workspace.
pub fn shared_words(n: usize) -> Option<String> {
    match n {
        0 => None,
        1 => Some("1 Pilot shared".to_string()),
        k => Some(format!("{k} Pilots shared")),
    }
}

/// Remove is offered for anyone but the person and an owner (the core refuses those too).
pub fn can_remove(v: &View, m: &Member) -> bool {
    let hosted = matches!(v.sharing, Some(Sharing::Here { .. }));
    v.can_admin && m.id != ME && m.role != role_word(Role::Owner.as_str()) && (m.key.is_none() || hosted)
}

/// An invite this computer can still take back.
fn open(state: &str) -> bool {
    matches!(state, "sending" | "waiting" | "delivered")
}

/// What the last Invite came to: it left this computer for the person named, or it did not, and why.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Sent(String),
    NotSent(String, NotSent),
}

pub const NOT_SENT: &str = "Not sent.";

/// The line under Invite for `said`: its first words in their own colour when it was not sent, then what is true and
/// what to do now, in the words People shows. The relay's own error stays out of it.
pub fn said_line(said: &Said) -> (Option<&'static str>, String) {
    let rest = match said {
        Said::Sent(who) => return (None, format!("Sent to {who}. Their code is copied: they join with it.")),
        Said::NotSent(_, NotSent::NoRelay) => nova_data::sequence_core::members::NO_RELAY_SENTENCE.into(),
        Said::NotSent(who, NotSent::NotAContact) => format!("{who} is not a contact you can send to. In People, choose Show advanced and add their card, then invite again."),
        Said::NotSent(_, NotSent::Unreachable(_)) => "The relay could not be reached. Check the Relay URL in People under Show advanced, or try again later.".into(),
        Said::NotSent(_, NotSent::Refused(_)) => "The relay turned it down. Try again later.".into(),
    };
    (Some(NOT_SENT), rest)
}

/// Why the invite did not leave this computer, when that is the core's refusal (`not_sent`).
fn not_sent(e: &str) -> Option<NotSent> {
    let v: nova_data::serde_json::Value = crate::json_from_str(e).unwrap_or_default();
    if v["code"] != "not_sent" {
        return None;
    }
    nova_data::serde_json::from_value(v["detail"].clone()).ok()
}

struct State {
    invitee: Entity<TextField>,
    /// The workspace the last Invite was pressed on, and what it came to: drawn on that workspace's page only.
    said: Option<(String, Said)>,
    /// Scenes: how the sample workspace is shared, as staged.
    sample_sharing: Option<Sharing>,
    /// The workspace and the member shown on their own (their row was pressed); the list while `None`.
    person: Option<(String, String)>,
    /// What the page asks once before it acts, drawn where it was pressed.
    ask: Option<Ask>,
    /// Scenes: the person's team (`Api::team_view`) as staged, and the time it is read at.
    team: Option<(nova_data::serde_json::Value, i64)>,
}

/// An act Team asks about once before it acts: take a member out (the workspace, their id), or leave the workspace.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Remove(String, String),
    Leave(String),
}
impl gpui::Global for State {}

/// Team opens on its list: a member shown on their own the last time is not shown again.
pub fn opened(cx: &mut App) {
    let s = state(cx);
    (s.person, s.ask) = (None, None);
}

thread_local! {
    /// Scenes: the page draws as the last Invite left it.
    static STAGE: std::cell::RefCell<Option<Said>> = const { std::cell::RefCell::new(None) };
    /// Scenes: how the sample workspace is shared.
    static SHARING: std::cell::RefCell<Option<Sharing>> = const { std::cell::RefCell::new(None) };
    /// Scenes: the member the page shows on their own.
    static PERSON: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    /// Scenes: what the page asks about.
    static ASK: std::cell::RefCell<Option<Ask>> = const { std::cell::RefCell::new(None) };
    /// Scenes: the person's team, as `Api::team_view` gives it, and the time it is read at.
    static TEAM: std::cell::RefCell<Option<(nova_data::serde_json::Value, i64)>> = const { std::cell::RefCell::new(None) };
    /// Scenes: the member whose role menu opens once their row has drawn, and the frames left to try.
    static ROLE_MENU: std::cell::RefCell<Option<(String, u8)>> = const { std::cell::RefCell::new(None) };
}

/// Scenes: the page asks `ask`, as its first press leaves it.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_ask(ask: Ask) {
    ASK.with(|a| *a.borrow_mut() = Some(ask));
}

/// Scenes: member `id`'s role menu is open.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_role_menu(id: &str) {
    ROLE_MENU.with(|m| *m.borrow_mut() = Some((id.to_string(), 10)));
}

/// Scenes: the page shows member `id` on their own, as a press of their row leaves it.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_person(id: &str) {
    PERSON.with(|p| *p.borrow_mut() = Some(id.to_string()));
}

/// Scenes: the person runs team `view` (as `Api::team_view` gives it), read at `now`.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_team(view: nova_data::serde_json::Value, now: i64) {
    TEAM.with(|t| *t.borrow_mut() = Some((view, now)));
}

/// Scenes: a team the person moved to another of their computers, its hand-over over: Bo never caught up, Cy did.
#[cfg(any(test, feature = "catalog"))]
pub fn behind_sample() -> (nova_data::serde_json::Value, i64) {
    let view = nova_data::serde_json::json!({ "id": "acme", "name": "Harbor crew", "me": "owner", "hand_over_ends_at": 1_000,
        "people": [
            { "key": "a1", "name": "You", "role": "owner", "caught_up": true },
            { "key": "b2", "name": "Bo Chen", "role": "member", "caught_up": false },
            { "key": "c3", "name": "Cy Okafor", "role": "admin", "caught_up": true } ] });
    (view, 2_000)
}

/// Scenes: the sample workspace is shared as `sharing` says.
#[cfg(any(test, feature = "catalog"))]
pub fn stage_sharing(sharing: Sharing) {
    SHARING.with(|s| *s.borrow_mut() = Some(sharing));
}

/// Scenes: the Invite row reads `said`, as a press of Invite leaves it.
#[cfg(any(test, feature = "catalog"))]
pub fn stage(said: Said) {
    STAGE.with(|s| *s.borrow_mut() = Some(said));
}

fn state(cx: &mut App) -> &mut State {
    if cx.try_global::<State>().is_none() {
        let invitee = cx.new(|cx| TextField::new("Name or email", Type::BODY, cx));
        cx.set_global(State { invitee, said: None, sample_sharing: None, person: None, ask: None, team: None });
    }
    cx.global_mut::<State>()
}

fn invitee(cx: &mut App) -> Entity<TextField> {
    state(cx).invitee.clone()
}

fn bad(e: impl Into<SharedString>, detail: impl Into<SharedString>, cx: &mut App) {
    overlays::toast(Toast::error(e).detail(detail), cx);
}

fn do_invite(ws: &str, cx: &mut App) {
    let field = invitee(cx);
    let who = field.read(cx).text().trim().to_string();
    if who.is_empty() {
        state(cx).said = None;
        return bad("Could not invite", "Write who to invite.", cx);
    }
    let Some(api) = nova_data::api(cx) else { return overlays::toast(Toast::done("Sample team"), cx) };
    // Only the relay carries an invite to the other person; with none, or one that does not take it, it is not sent.
    let said = match api.members_invite(member_key(ws), ME.into(), who.clone(), None) {
        Ok(inv) => {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(inv.code));
            field.update(cx, |f, cx| f.set_text("", cx));
            Some(Said::Sent(who))
        }
        Err(e) => match not_sent(&e) {
            Some(why) => Some(Said::NotSent(who, why)),
            None => {
                bad("Could not invite", plain(&e), cx);
                None
            }
        },
    };
    state(cx).said = said.map(|s| (ws.to_string(), s));
    cx.refresh_windows();
}

/// The line under the Invite row, the card's width and wrapping, so the field keeps its room at any window size.
fn said_el(said: &Said, cx: &App) -> Div {
    let t = cx.theme();
    let (lead, rest) = said_line(said);
    let sel = if matches!(said, Said::Sent(_)) { "team-invite-sent" } else { "team-invite-not-sent" };
    let mut d = div().debug_selector(move || sel.into()).px(u(super::ui::ROW_PAD)).pb(u(nova_kit::units::sp_8)).flex().gap(u(nova_kit::units::sp_2));
    if let Some(l) = lead {
        d = d.child(label(l, super::ui::ROW_DETAIL, t.warn));
    }
    d.child(div().flex_1().min_w_0().child(label(rest, super::ui::ROW_DETAIL, t.text2).whitespace_normal().flex_shrink(1.)))
}

/// Invite a friend: the workspace is shared on the first invite, then the invite is stored and sent.
fn do_invite_friend(ws: &str, key: &str, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return overlays::toast(Toast::done("Sample team"), cx) };
    let shared = api.store.lock().ok().and_then(|s| s.workspace(ws).ok().flatten()).is_some_and(|w| w.team.is_some());
    // Sharing runs on peer chats: on a computer that has not accepted their notice, this press is the yes.
    let sent = match shared {
        true => Ok(()),
        false => super::people::accept_first(cx).and_then(|()| api.ws_share(ws.into()).map(|_| ())),
    };
    if let Err(e) = sent.and_then(|_| api.ws_invite(ws.into(), key.into(), None).map(|_| ())) {
        bad("Could not invite", plain(&e), cx);
    }
    cx.refresh_windows();
}

fn do_withdraw(id: &str, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return overlays::toast(Toast::done("Sample team"), cx) };
    if let Err(e) = api.ws_withdraw(id.into()) {
        bad("Could not withdraw", plain(&e), cx);
    }
    cx.refresh_windows();
}

thread_local! {
    /// Tests: what the sample was asked to do, in order.
    #[cfg(test)]
    static SAMPLE_DID: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The sample (no data) changes nothing and says so; a test reads what it was asked to do.
fn sample_act(what: String, cx: &mut App) {
    #[cfg(test)]
    SAMPLE_DID.with(|d| d.borrow_mut().push(what));
    #[cfg(not(test))]
    let _ = what;
    overlays::toast(Toast::done("Sample team"), cx)
}

fn do_leave(ws: &str, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return sample_act(format!("leave {ws}"), cx) };
    if let Err(e) = api.ws_leave(ws.into()) {
        bad("Could not leave", plain(&e), cx);
    }
    cx.refresh_windows();
}

thread_local! {
    /// Where Team's Invite is drawn, so its picker drops from it.
    static INVITE_SLOT: overlays::AnchorSlot = overlays::AnchorSlot::new();
}

/// The picker's width: a friend's name and its face.
const PICKER_W: f32 = 260.;

/// Team's route arg that opens it with its Invite's picker (the switcher's Invite people).
pub const INVITE_ARG: &str = "invite";

thread_local! {
    /// The frames Team still tries to open its Invite's picker in, once its Invite has drawn.
    static PICK_TRIES: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// The next drawing of Team opens its Invite's picker.
pub fn invite_next() {
    PICK_TRIES.with(|p| p.set(10));
}

/// Opens the picker once Team's Invite has drawn (its anchor is a drawn frame's): not drawn yet, the next frame tries.
fn pick_after_draw(ws: SharedString, friends: Vec<Friend>, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |w, cx| {
        if INVITE_SLOT.with(|s| s.rect(cx)).is_none() {
            PICK_TRIES.with(|p| p.set(p.get().saturating_sub(1)));
            return w.refresh();
        }
        PICK_TRIES.with(|p| p.set(0));
        picker(&ws, &friends, w, cx);
    });
}

/// A friend the picker offers: no open invite to this workspace (a declined or expired one is offered again).
fn offered(f: &Friend) -> bool {
    f.invite.as_ref().is_none_or(|(_, s)| !open(s) && s != "withdrawing")
}

/// Up to two initials for a name's face.
fn initials(name: &str) -> String {
    name.split_whitespace().filter_map(|p| p.chars().next()).take(2).collect::<String>().to_uppercase()
}

/// Team's one Invite, on its title row: it opens the picker.
fn invite_el(ws: &SharedString, friends: &[Friend]) -> Div {
    let (ws, friends) = (ws.clone(), friends.to_vec());
    div()
        .debug_selector(|| "team-invite".into())
        .relative()
        .flex_none()
        .child(Button::setting("team-invite-btn", "Invite", ButtonKind::Secondary).icon("plus").on_click(move |_, w, cx| picker(&ws, &friends, w, cx)))
        .child(INVITE_SLOT.with(|s| s.probe()))
}

/// The friends with no open invite here, one click each, then Add friend.
fn picker(ws: &SharedString, friends: &[Friend], window: &mut Window, cx: &mut App) {
    let Some(anchor) = INVITE_SLOT.with(|s| s.rect(cx)) else { return };
    let mut entries: Vec<MenuEntry> = friends
        .iter()
        .enumerate()
        .filter(|(_, f)| offered(f))
        .map(|(i, f)| {
            let (ws, key) = (ws.clone(), f.key.clone());
            let face = Lead::Avatar(initials(&f.name).into(), crate::people::fill(&f.key));
            MenuEntry::Item(MenuItem::new(format!("pick-{i}"), face, f.name.clone()).on_select(move |_, cx| do_invite_friend(&ws, &key, cx)))
        })
        .collect();
    if !entries.is_empty() {
        entries.push(MenuEntry::Divider);
    }
    entries.push(MenuEntry::Item(MenuItem::new("add", Lead::Icon("plus"), super::people::ADD_FRIEND).on_select(super::people::add_friend)));
    overlays::open_menu("team-invite-menu", anchor, overlays::Placement::MENU, PICKER_W, entries, None, None, window, cx);
}

/// An open invite as a row of the member list: the friend, the invite's sentence, Invited, and Withdraw while it can
/// be taken back.
fn invited_el(i: usize, f: &Friend, id: &str, state: &str, cx: &App) -> Div {
    let withdraw = open(state).then(|| {
        let id = id.to_string();
        div().debug_selector(move || format!("team-invited-withdraw-{i}")).flex_none().child(
            Button::setting(gpui::ElementId::Name(format!("team-invited-withdraw-btn-{i}").into()), "Withdraw", ButtonKind::Secondary).on_click(move |_, _, cx| do_withdraw(&id, cx)),
        )
    });
    // A withdraw on its way is no invite any more: its sentence says so, with no pill and nothing to press.
    let pill = open(state).then(|| pill_tag("Invited", None, cx));
    let right = div().flex_none().flex().items_center().gap(u(nova_kit::units::sp_6)).children(pill).children(withdraw);
    entry(format!("team-invited-{i}"), Some(f.name.clone()), ws_sentence(state, &f.name, "", ""), Some(right), cx)
}

/// One entry of a sharing section: a name, its sentence wrapped under it (never cut), and its button on the right.
fn entry(sel: String, title: Option<String>, line: String, right: Option<Div>, cx: &App) -> Div {
    let t = cx.theme();
    let text = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(u(nova_kit::controls::card::DETAIL_GAP))
        .children(title.map(|n| label(n, super::ui::ROW_LABEL, t.text1).whitespace_normal()))
        .children((!line.is_empty()).then(|| label(line, super::ui::ROW_DETAIL, t.text2).whitespace_normal()));
    div()
        .debug_selector(move || sel)
        .min_h(u(super::ui::ONE_LINE_H))
        .px(u(super::ui::ROW_PAD))
        .py(u(nova_kit::units::sp_6))
        .flex()
        .items_center()
        .gap(u(nova_kit::units::sp_8))
        .child(text)
        .children(right)
}

/// A workspace another computer hosts: where, and Leave (or that leaving waits for that computer), which asks once.
fn joined_el(ws: &SharedString, name: &str, host: &str, leaving: bool, asking: bool, cx: &App) -> Div {
    let line = match asking && !leaving {
        true => leave_words(name, host),
        false => ws_sentence(if leaving { "leaving" } else { "hosted" }, host, "", ""),
    };
    let ws = ws.clone();
    let leave = (!leaving).then(|| match asking {
        true => asked("team-leave", "Leave", move |cx| do_leave(&ws, cx)),
        false => div().debug_selector(|| "team-leave".into()).flex_none().child(Button::setting("team-leave-btn", "Leave", ButtonKind::Secondary).on_click(move |_, w, cx| {
            state(cx).ask = Some(Ask::Leave(ws.to_string()));
            w.refresh();
        })),
    });
    open_section("Shared", None, cx).debug_selector(|| "team-shared".into()).child(entry("team-hosted".into(), None, line, leave, cx))
}

/// What Remove does, said while it asks.
pub fn remove_words(who: &str, workspace: &str) -> String {
    format!("{who} loses access to {workspace}.")
}

/// What Leave does, said while it asks: the workspace goes from this computer and stays on the host's.
pub fn leave_words(workspace: &str, host: &str) -> String {
    format!("{workspace} leaves this computer. It stays on {host}'s computer.")
}

/// The one ask, in place of what was pressed: Cancel, then the act in its own colour. Neither presses the row under it.
fn asked(sel: &str, act: &'static str, on_yes: impl Fn(&mut App) + 'static) -> Div {
    let (yes, no) = (format!("{sel}-yes"), format!("{sel}-cancel"));
    let cancel = Button::setting(gpui::ElementId::Name(format!("{no}-btn").into()), "Cancel", ButtonKind::Secondary).on_click(|_, w, cx| {
        cx.stop_propagation();
        state(cx).ask = None;
        w.refresh();
    });
    let act = Button::setting(gpui::ElementId::Name(format!("{yes}-btn").into()), act, ButtonKind::Destructive).on_click(move |_, _, cx| {
        cx.stop_propagation();
        // Acts only while it is still asked: a second click in the same frame finds it answered.
        if state(cx).ask.take().is_some() {
            on_yes(cx);
        }
    });
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(u(nova_kit::units::sp_6))
        .child(div().debug_selector(move || no).child(cancel))
        .child(div().debug_selector(move || yes).child(act))
}

/// The roles Team offers in a shared workspace's chain: the word drawn and the one `ws_set_role` takes.
const ROLES: [(&str, &str); 2] = [("Admin", "admin"), ("Member", "member")];

/// The role menu's width: its longest word and a check.
const ROLE_MENU_W: f32 = 180.;

/// Member `m`'s role menu, for a friend in the shared chain: Admin and Member, then Remove, which asks on their row.
fn role_menu(ws: &SharedString, m: &Member, anchor: overlays::Rect, window: &mut Window, cx: &mut App) {
    let mut entries: Vec<MenuEntry> = vec![];
    if let Some(key) = &m.key {
        for (word, role) in ROLES {
            let had = m.role == word;
            let (ws, key) = (ws.clone(), key.clone());
            let lead = if had { Lead::Icon("check") } else { Lead::None };
            entries.push(MenuEntry::Item(MenuItem::new(role, lead, word).on_select(move |_, cx| if !had { do_set_role(&ws, &key, role, cx) })));
        }
        entries.push(MenuEntry::Divider);
    }
    let ask = Ask::Remove(ws.to_string(), m.id.clone());
    entries.push(MenuEntry::Item(MenuItem::new("remove", Lead::Icon("trash"), "Remove").on_select(move |w, cx| {
        state(cx).ask = Some(ask.clone());
        w.refresh();
    })));
    overlays::open_menu("team-role-menu", anchor, overlays::Placement::MENU, ROLE_MENU_W, entries, None, None, window, cx);
}

/// Remove for a member of this store's own roster: it asks on their row, as the role menu's Remove does.
fn remove_el(ws: &SharedString, m: &Member) -> Div {
    let (ask, id) = (Ask::Remove(ws.to_string(), m.id.clone()), m.id.clone());
    div().debug_selector(move || format!("team-remove-{id}")).flex_none().child(
        Button::setting(gpui::ElementId::Name(format!("team-remove-btn-{}", m.id).into()), "Remove", ButtonKind::Secondary).on_click(move |_, w, cx| {
            // Remove is its own act, not a press of the row under it.
            cx.stop_propagation();
            state(cx).ask = Some(ask.clone());
            w.refresh();
        }),
    )
}

/// Member `m`'s role as a select that opens their role menu; a press is not one of the row under it.
fn role_el(ws: &SharedString, m: &Member, window: &mut Window, cx: &mut App) -> Div {
    let slot = overlays::AnchorSlot::new();
    let probe = slot.probe();
    if ROLE_MENU.with(|r| r.borrow().as_ref().is_some_and(|(id, _)| *id == m.id)) {
        menu_after_draw(ws.clone(), m.clone(), slot.clone(), window, cx);
    }
    let (ws, who) = (ws.clone(), m.clone());
    let pick = select_hover(gpui::ElementId::Name(format!("team-role-btn-{}", m.id).into()), m.role.clone(), None, false, false, window, cx).on_click(move |_, w, cx| {
        cx.stop_propagation();
        if let Some(anchor) = slot.rect(cx) {
            role_menu(&ws, &who, anchor, w, cx);
        }
    });
    let id = m.id.clone();
    div().debug_selector(move || format!("team-role-{id}")).relative().flex_none().child(pick).child(probe)
}

/// Scenes: opens `m`'s role menu once their role has drawn (its anchor is a drawn frame's); not drawn yet, the next
/// frame tries, a few times.
fn menu_after_draw(ws: SharedString, m: Member, slot: overlays::AnchorSlot, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |w, cx| {
        let Some((id, tries)) = ROLE_MENU.with(|r| r.borrow_mut().take()) else { return };
        match slot.rect(cx) {
            Some(anchor) => role_menu(&ws, &m, anchor, w, cx),
            None if tries > 0 => {
                ROLE_MENU.with(|r| *r.borrow_mut() = Some((id, tries - 1)));
                w.refresh();
            }
            None => {}
        }
    });
}

/// Make `key` (a friend in the shared chain) an admin or a member: the computer that hosts it signs the change.
fn do_set_role(ws: &str, key: &str, role: &str, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return sample_act(format!("set_role {ws} {key} {role}"), cx) };
    if let Err(e) = api.ws_set_role(ws.into(), key.into(), role.into()) {
        bad("Could not change the role", plain(&e), cx);
    }
    cx.refresh_windows();
}

/// Remove a member: one in the shared chain by its key, through the computer that hosts it; else from this store.
fn do_remove(ws: &str, id: &str, key: Option<&str>, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return sample_act(format!("remove {ws} {}", key.unwrap_or(id)), cx) };
    let removed = match key {
        Some(k) => api.ws_remove(ws.into(), k.into()).map(|_| ()),
        None => api.members_remove(member_key(ws), ME.into(), id.into()).map(|_| ()),
    };
    match removed {
        Ok(_) => overlays::toast(Toast::done("Removed"), cx),
        Err(e) => bad("Could not remove", plain(&e), cx),
    }
    cx.refresh_windows();
}

/// The workspace to show: the slug's, else the one the sidebar shows (`current_id`: the kept one, else the first that
/// is not Personal), else the first the person has. Taking the first of the list showed Personal's Team beside a team
/// workspace's sidebar when the pick was kept only in the store.
pub(super) fn workspace_id(arg: &str, cx: &mut App) -> Option<String> {
    use crate::pages::foundations::workspace;
    if !arg.is_empty() {
        return Some(arg.to_string());
    }
    nova_data::api(cx)
        .and_then(|api| workspace::current_id(&api))
        .or_else(|| workspace::current(cx).map(|s| s.to_string()))
        .or_else(|| ui(cx).workspaces().first().map(|w| w.id.to_string()))
}

pub fn page(arg: &str, window: &mut Window, cx: &mut App) -> Div {
    let view = match nova_data::api(cx) {
        None => {
            if let Some(staged) = SHARING.with(|s| s.borrow_mut().take()) {
                state(cx).sample_sharing = Some(staged);
            }
            let mut v = View { sharing: state(cx).sample_sharing.clone(), ..sample() };
            if matches!(v.sharing, Some(Sharing::Here { shared: true, .. })) {
                // As on the computer that hosts it: Cy is a friend whose computer is in the shared chain.
                v.members.iter_mut().filter(|m| m.id == "cy").for_each(|m| (m.role, m.key) = ("Member".into(), Some("cy".into())));
            }
            if matches!(v.sharing, Some(Sharing::Joined { .. })) {
                // As on a computer that joined: the shared chain's role, and nothing to manage here.
                (v.my_role, v.can_admin) = ("Member".into(), false);
                v.members.iter_mut().filter(|m| m.id == ME).for_each(|m| m.role = "Member".into());
            }
            Ok(v)
        }
        Some(api) => match workspace_id(arg, cx) {
            Some(ws) => {
                let read = read(&api.store.lock().unwrap(), &ws, ME);
                read.map(|mut v| {
                    v.sharing = shared(&api, &ws, &mut v, cx);
                    v
                })
            }
            // No workspace: the title alone (no empty-state filler).
            None => return column("Team", None, cx),
        },
    };
    let mut v = match view {
        Ok(v) => v,
        Err(e) => return column("Team", None, cx).child(super::ui::lead(meta(e, cx))),
    };
    let ws: SharedString = v.id.clone().into();
    if let Some(staged) = STAGE.with(|s| s.borrow_mut().take()) {
        state(cx).said = Some((v.id.clone(), staged));
    }
    v.relay = match nova_data::api(cx) {
        Some(api) => api.relay_url().ok().flatten().is_some(),
        // Scenes: a staged relay outcome draws the row it belongs to.
        None => state(cx).said.is_some(),
    };
    let joined = matches!(v.sharing, Some(Sharing::Joined { .. }));
    let friends: &[Friend] = match &v.sharing {
        Some(Sharing::Here { friends, .. }) => friends,
        _ => &[],
    };
    if let Some(id) = PERSON.with(|p| p.borrow_mut().take()) {
        state(cx).person = Some((v.id.clone(), id));
    }
    if let Some(ask) = ASK.with(|a| a.borrow_mut().take()) {
        state(cx).ask = Some(ask);
    }
    let mut ask = state(cx).ask.clone();
    if let Some(Ask::Remove(on, id)) = &ask {
        if *on == v.id && !v.members.iter().any(|m| m.id == *id && can_remove(&v, m)) {
            (state(cx).ask, ask) = (None, None);
        }
    }
    // Each member's runs and tokens over Usage's window; a person from the shared chain has no row here.
    let stats = super::metrics::load_for(&v.id, cx).map(|(m, _)| m.members).unwrap_or_default();
    let row_of = |id: &str| stats.iter().find(|r| r.id == id);
    let alone = state(cx).person.clone().filter(|(on, _)| *on == v.id).and_then(|(_, id)| v.members.iter().find(|m| m.id == id));
    if let Some((m, r)) = alone.and_then(|m| row_of(&m.id).map(|r| (m, r))) {
        return person_page(m, r, window, cx);
    }
    let header = (v.can_admin && !joined && !v.personal).then(|| invite_el(&ws, friends).into_any_element());
    match header.is_some() {
        true if PICK_TRIES.with(|p| p.get()) > 0 => pick_after_draw(ws.clone(), friends.to_vec(), window, cx),
        // No Invite here (Personal, a joined workspace, a member): nothing to open.
        false => PICK_TRIES.with(|p| p.set(0)),
        true => {}
    }
    let page = column("Team", header, cx);

    if v.personal {
        let new = div().debug_selector(|| "team-new-workspace".into()).flex_none().child(
            Button::setting("team-new-workspace-btn", "New workspace", ButtonKind::Secondary).on_click(|_, w, cx| crate::pages::foundations::workspace::open_here(w, cx)),
        );
        let personal = open_section("Personal", None, cx).debug_selector(|| "team-personal".into()).child(entry("team-personal-line".into(), None, PERSONAL.into(), Some(new), cx));
        return page.child(super::ui::lead(personal));
    }

    let invited: Vec<(usize, &Friend, &str, &str)> = match v.can_admin {
        true => friends.iter().enumerate().filter(|(_, f)| !offered(f)).filter_map(|(i, f)| f.invite.as_ref().map(|(id, s)| (i, f, id.as_str(), s.as_str()))).collect(),
        false => vec![],
    };
    let usage = div().debug_selector(|| "team-usage".into()).flex_none().child(
        Button::quiet_text("team-usage-btn", "See all usage").on_click(|_, w, cx| super::navigate(nova_shell::Route::SettingsPage("usage".into()), w, cx)),
    );
    let mut members = open_section("Members", Some(usage.into_any_element()), cx).debug_selector(|| "team-members".into());
    let n = v.members.len() + invited.len();
    for (i, m) in v.members.iter().enumerate() {
        // While Remove asks, the row says what it does in a line that wraps (never cut), Cancel and Remove beside it.
        if can_remove(&v, m) && ask == Some(Ask::Remove(v.id.clone(), m.id.clone())) {
            let (ws, id, key) = (ws.clone(), m.id.clone(), m.key.clone());
            let yes = asked(&format!("team-remove-{}", m.id), "Remove", move |cx| do_remove(&ws, &id, key.as_deref(), cx));
            members = members.child(entry(format!("team-member-{}", m.id), Some(shown_name(m)), remove_words(&shown_name(m), &v.name), Some(yes), cx));
            continue;
        }
        let mut r = row(gpui::ElementId::Name(format!("team-member-{}", m.id).into()), shown_name(m)).flush().last(i + 1 == n);
        if m.id == ME {
            r = r.after(meta("You", cx));
        }
        let line: Vec<String> = [row_of(&m.id).map(super::metrics::runs_tokens_words), shared_words(m.agents)].into_iter().flatten().collect();
        if !line.is_empty() {
            r = r.sub(line.join(", "));
        }
        // A member with runs here opens on their own.
        if row_of(&m.id).is_some() {
            let (ws, id) = (v.id.clone(), m.id.clone());
            r = r.on_click(move |_, w, cx| {
                state(cx).person = Some((ws.clone(), id.clone()));
                w.refresh();
            });
        }
        r = match (can_remove(&v, m), &m.key) {
            // A friend in the shared chain: the role is a menu, Remove in it.
            (true, Some(_)) => r.right(role_el(&ws, m, window, cx)),
            // This store's own roster has no role change: the role in words, and Remove beside it.
            (true, None) => r.right(pill_tag(m.role.clone(), None, cx)).right(remove_el(&ws, m)),
            (false, _) => r.right(pill_tag(m.role.clone(), None, cx)),
        };
        members = members.child(r);
    }
    for (i, f, id, s) in &invited {
        members = members.child(invited_el(*i, f, id, s, cx));
    }
    // Before the first share: what sharing it means, under the people it would be shared with.
    if let Some(Sharing::Here { shared: false, friends }) = &v.sharing {
        if v.can_admin && !friends.is_empty() {
            // The first invite is also the yes to peer chats on a computer that has not given it: their words first.
            let consented = nova_data::peers(cx).is_none_or(|p| nova_data::peers::consented(&p));
            let words = match consented {
                true => WS_SHARED_NOTICE.to_string(),
                false => format!("{} {WS_SHARED_NOTICE}", nova_data::seq_shell::peers::RISK_NOTICE),
            };
            let t = cx.theme();
            let notice = label(words, super::ui::ROW_DETAIL, t.text2).whitespace_normal().flex_shrink(1.);
            members = members.child(div().debug_selector(|| "team-shared-notice".into()).px(u(super::ui::ROW_PAD)).pb(u(nova_kit::units::sp_8)).child(notice));
        }
    }
    let mut page = page.child(super::ui::lead(members));

    if let Some((team, people)) = behind(cx) {
        page = page.child(super::ui::gap(super::ui::SECTION_GAP, behind_el(&team, &people, cx)));
    }

    if let Some(Sharing::Joined { host, leaving }) = &v.sharing {
        let asking = ask == Some(Ask::Leave(v.id.clone()));
        page = page.child(super::ui::gap(super::ui::SECTION_GAP, joined_el(&ws, &v.name, host, *leaving, asking, cx)));
    }

    // By name or email: only through a relay, so only while one is set (People, Show advanced).
    if v.can_admin && !joined && v.relay {
        let field = invitee(cx);
        let said = state(cx).said.clone().filter(|(on, _)| *on == v.id).map(|(_, s)| said_el(&s, cx));
        let ws2 = ws.clone();
        let invite = open_section("Invite", None, cx).debug_selector(|| "team-invite-section".into()).child(
            row("team-invite-row", "Invite someone").flush()
                .fill()
                .right(div().debug_selector(|| "team-invite-field".into()).flex_1().min_w_0().max_w(u(280.)).child(pill_host_h(&field, None, nova_kit::units::sp_14, false, cx)))
                .right(div().debug_selector(|| "team-invite-go".into()).flex_none().child(Button::setting("team-invite-go", "Invite", ButtonKind::Secondary).on_click(move |_, _, cx| do_invite(&ws2, cx))))
                .last(true),
        );
        let invite = match said {
            Some(said) => invite.child(said),
            None => invite,
        };
        page = page.child(super::ui::gap(super::ui::SECTION_GAP, invite));
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use nova_shell::{Chrome, Route};

    /// Two workspaces on the person's data: one they own, one where they are a plain member. Returns (mine, theirs).
    fn two(cx: &mut TestAppContext) -> (String, String) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("team-page");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mine = api.workspaces_create("Mine".into(), ME.into()).unwrap().id;
        let s = api.store.lock().unwrap();
        let net = nova_data::sequence_core::members::Loopback::default();
        let cy = s.workspace_invite(&net, &mine, ME, "cy", Role::Viewer).unwrap();
        s.accept_invite(&net, &cy.code, "cy", "Cy", &[]).unwrap();
        let theirs = s.create_workspace("Theirs", "ana").unwrap().id;
        let inv = s.workspace_invite(&net, &theirs, "ana", ME, Role::Member).unwrap();
        s.accept_invite(&net, &inv.code, ME, "Me", &[]).unwrap();
        (mine, theirs)
    }

    fn open(slug: String, cx: &mut TestAppContext) -> &mut gpui::VisualTestContext {
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::SettingsPage(slug.into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(900.)));
        vcx.run_until_parked();
        vcx
    }

    /// A member who is no admin sees the roster and no Invite or Remove; an admin sees both.
    #[gpui::test]
    fn only_an_admin_sees_invite_and_remove(cx: &mut TestAppContext) {
        let (mine, theirs) = two(cx);
        let vcx = open(format!("team/{theirs}"), cx);
        assert!(vcx.debug_bounds("team-members").is_some(), "the roster draws");
        assert!(vcx.debug_bounds("team-member-ana").is_some(), "Ana is listed");
        assert!(vcx.debug_bounds("team-invite").is_none(), "a member has no Invite");
        assert!(vcx.debug_bounds("team-remove-ana").is_none() && vcx.debug_bounds("team-remove-me").is_none(), "a member has no Remove");

        let vcx = open(format!("team/{mine}"), cx);
        // Contract change: Team's one Invite is its title row's (the name field shows only with a relay set).
        assert!(vcx.debug_bounds("team-invite").is_some(), "an owner has Invite");
        assert!(vcx.debug_bounds("team-remove-cy").is_some(), "an owner can remove Cy");
        assert!(vcx.debug_bounds("team-remove-me").is_none(), "never offered on oneself");
    }

    /// Types `who` into Invite and presses it on the admin's workspace; the page after it.
    fn invite<'a>(who: &str, mine: &str, cx: &'a mut TestAppContext) -> &'a mut gpui::VisualTestContext {
        let vcx = open(format!("team/{mine}"), cx);
        let field = vcx.update(|_, cx| invitee(cx));
        vcx.update(|w, cx| field.update(cx, |f, cx| { let _ = w; f.set_text(who, cx) }));
        let go = vcx.debug_bounds("team-invite-go").expect("Invite draws");
        vcx.simulate_click(go.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        vcx
    }

    fn toasts(vcx: &mut gpui::VisualTestContext) -> Vec<SharedString> {
        vcx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts())
    }

    /// No pending invite and no member for Bo: nothing on this computer reads as invited.
    fn nobody_invited(mine: &str, cx: &mut gpui::VisualTestContext) {
        let api = cx.update(|_, cx| nova_data::api(cx).unwrap());
        let s = api.store.lock().unwrap();
        assert!(s.invites(&member_key(mine)).unwrap().iter().all(|i| i.state != "pending"), "no open invite");
        assert!(s.workspace_members(mine).unwrap().iter().all(|m| m.name != "Bo"), "Bo is no member");
        drop(s);
        assert!(cx.debug_bounds("team-member-Bo").is_none());
    }

    /// Bo's contact card, on the relay at `url`: this computer's own card under Bo's name (a real key to seal to).
    fn bo_on(url: &str, cx: &mut gpui::VisualTestContext) {
        let api = cx.update(|_, cx| nova_data::api(cx).unwrap());
        api.relay_set_url(Some(url.into())).unwrap();
        let mut card = api.relay_card().unwrap();
        card["name"] = "Bo".into();
        api.relay_add_contact(card).unwrap();
    }

    /// The words every label drew in one frame.
    fn words(vcx: &mut gpui::VisualTestContext) -> Vec<String> {
        vcx.run_until_parked();
        vcx.update(|w, cx| {
            w.refresh();
            let ((), words) = nova_kit::typeface::words_in(|| w.draw(cx).clear(cx));
            words.into_iter().map(|s| s.to_string()).collect()
        })
    }

    /// The line under Invite reads `lead` then `rest`, word for word, and nothing of the relay's own error.
    fn reads(vcx: &mut gpui::VisualTestContext, lead: Option<&str>, rest: &str) {
        let w = words(vcx);
        assert!(w.iter().any(|x| x == rest), "{rest:?} is drawn: {w:?}");
        assert_eq!(w.iter().any(|x| x == "Not sent."), lead.is_some(), "{w:?}");
        assert!(w.iter().all(|x| !x.contains("127.0.0.1") && !x.contains("refused") && !x.contains("relay box")), "{w:?}");
    }

    /// A relay on this computer that answers every request with `status`.
    fn answering(status: u16) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                use std::io::{Read, Write};
                let mut c = c;
                let _ = c.read(&mut [0u8; 65536]);
                let _ = write!(c, "HTTP/1.1 {status} No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                // Read what is left before closing, so the close is not a reset the client reads as unreachable.
                let _ = c.shutdown(std::net::Shutdown::Write);
                let _ = c.read_to_end(&mut Vec::new());
            }
        });
        url
    }

    /// A relay address nothing listens on.
    fn closed() -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", l.local_addr().unwrap())
    }

    /// Contract change: with no relay the name field could only come to Not sent, so it is not drawn and Team's one
    /// Invite (its friends, then Add a friend) is the way in; with a relay set the field is there. Nothing is copied
    /// and nobody is invited by opening the page.
    #[gpui::test]
    fn the_name_field_shows_only_with_a_relay(cx: &mut TestAppContext) {
        let (mine, _) = two(cx);
        let vcx = open(format!("team/{mine}"), cx);
        assert!(vcx.debug_bounds("team-invite").is_some(), "the one Invite");
        assert!(vcx.debug_bounds("team-invite-field").is_none() && vcx.debug_bounds("team-invite-go").is_none(), "no relay, no name field");
        assert!(vcx.read_from_clipboard().is_none());
        nobody_invited(&mine, vcx);
        let api = vcx.update(|_, cx| nova_data::api(cx).unwrap());
        api.relay_set_url(Some(closed())).unwrap();
        let vcx = open(format!("team/{mine}"), cx);
        assert!(vcx.debug_bounds("team-invite-field").is_some() && vcx.debug_bounds("team-invite-go").is_some(), "with a relay, the field");
    }

    /// A relay is set but Bo is no contact: the relay is never asked, and the page says Bo is not a contact.
    #[gpui::test]
    fn an_invite_to_someone_not_a_contact_reads_not_sent(cx: &mut TestAppContext) {
        let (mine, _) = two(cx);
        let vcx = open(format!("team/{mine}"), cx);
        let api = vcx.update(|_, cx| nova_data::api(cx).unwrap());
        api.relay_set_url(Some(closed())).unwrap();
        let vcx = invite("Bo", &mine, cx);
        reads(vcx, Some(NOT_SENT), "Bo is not a contact you can send to. In People, choose Show advanced and add their card, then invite again.");
        assert!(vcx.read_from_clipboard().is_none());
        nobody_invited(&mine, vcx);
    }

    /// A relay that cannot be reached: not sent, said in plain words with what to do, nothing copied, nobody invited.
    #[gpui::test]
    fn an_invite_the_relay_cannot_take_reads_not_sent(cx: &mut TestAppContext) {
        let (mine, _) = two(cx);
        let vcx = open(format!("team/{mine}"), cx);
        bo_on(&closed(), vcx);
        let vcx = invite("Bo", &mine, cx);
        assert!(vcx.debug_bounds("team-invite-not-sent").is_some(), "the page says it was not sent");
        reads(vcx, Some(NOT_SENT), "The relay could not be reached. Check the Relay URL in People under Show advanced, or try again later.");
        assert!(vcx.read_from_clipboard().is_none());
        nobody_invited(&mine, vcx);
    }

    /// A relay that answers and refuses it: not sent, and the page says the relay turned it down.
    #[gpui::test]
    fn an_invite_the_relay_refuses_reads_not_sent(cx: &mut TestAppContext) {
        let (mine, _) = two(cx);
        let vcx = open(format!("team/{mine}"), cx);
        bo_on(&answering(503), vcx);
        let vcx = invite("Bo", &mine, cx);
        reads(vcx, Some(NOT_SENT), "The relay turned it down. Try again later.");
        assert!(vcx.read_from_clipboard().is_none());
        nobody_invited(&mine, vcx);
    }

    /// The relay (a mailbox on this computer) takes it: the page says it was sent and copies the code Bo joins with.
    #[gpui::test]
    fn an_invite_the_relay_takes_reads_sent(cx: &mut TestAppContext) {
        let (mine, _) = two(cx);
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || nova_data::sequence_core::memberrelay::serve(l));
        let vcx = open(format!("team/{mine}"), cx);
        bo_on(&url, vcx);
        let vcx = invite("Bo", &mine, cx);
        assert!(vcx.debug_bounds("team-invite-sent").is_some(), "the page says it was sent");
        assert!(vcx.debug_bounds("team-invite-not-sent").is_none());
        reads(vcx, None, "Sent to Bo. Their code is copied: they join with it.");
        let api = vcx.update(|_, cx| nova_data::api(cx).unwrap());
        let open: Vec<_> = api.store.lock().unwrap().invites(&member_key(&mine)).unwrap().into_iter().filter(|i| i.state == "pending").collect();
        assert_eq!(open.len(), 1, "one invite is out");
        assert_eq!(vcx.read_from_clipboard().and_then(|c| c.text()), Some(open[0].code.clone()), "its code is copied");
        assert!(vcx.debug_bounds("team-member-Bo").is_none(), "Bo is invited, not a member, until Bo joins");
    }

    /// What an Invite came to shows on the workspace it was pressed on, never on another; an empty Invite clears it.
    #[gpui::test]
    fn the_invite_line_belongs_to_its_workspace(cx: &mut TestAppContext) {
        let (mine, _) = two(cx);
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let other = api.workspaces_create("Other".into(), ME.into()).unwrap().id;
        // Contract change: the name field shows only with a relay set (Bo is no contact there, so it is not sent).
        api.relay_set_url(Some(closed())).unwrap();
        let vcx = invite("Bo", &mine, cx);
        assert!(vcx.debug_bounds("team-invite-not-sent").is_some());
        let vcx = open(format!("team/{other}"), cx);
        assert!(vcx.debug_bounds("team-invite-section").is_some(), "the other workspace has Invite");
        assert!(vcx.debug_bounds("team-invite-not-sent").is_none() && vcx.debug_bounds("team-invite-sent").is_none(), "nothing was pressed here");
        let vcx = open(format!("team/{mine}"), cx);
        assert!(vcx.debug_bounds("team-invite-not-sent").is_some(), "the first workspace still says it");
        let vcx = invite("", &mine, cx);
        assert!(vcx.debug_bounds("team-invite-not-sent").is_none(), "an empty Invite clears the last outcome");
    }

    /// Each reason in its own words; the core's other refusals are not a `not_sent`.
    #[test]
    fn the_invite_line_says_sent_or_not_and_why() {
        assert_eq!(said_line(&Said::Sent("Bo".into())), (None, "Sent to Bo. Their code is copied: they join with it.".into()));
        for why in [NotSent::NoRelay, NotSent::NotAContact, NotSent::Unreachable("x".into()), NotSent::Refused(503)] {
            let (lead, rest) = said_line(&Said::NotSent("Bo".into(), why.clone()));
            assert_eq!(lead, Some(NOT_SENT));
            assert!(!rest.contains(':') && !rest.contains(" x") && !rest.contains("503"), "{why:?}: {rest}");
        }
        assert_eq!(not_sent(r#"{"code":"not_sent","detail":{"reason":"refused","detail":503}}"#), Some(NotSent::Refused(503)));
        assert_eq!(not_sent(r#"{"code":"not_sent","detail":{"reason":"no_relay"}}"#), Some(NotSent::NoRelay));
        assert_eq!(not_sent(r#"{"code":"not_allowed","detail":"x"}"#), None);
    }

    /// With no relay set the page says the core's one sentence, the one `seqd ... invite` prints too.
    #[test]
    fn the_no_relay_line_is_the_sentence_seqd_prints() {
        let (_, rest) = said_line(&Said::NotSent("Bo".into(), NotSent::NoRelay));
        assert_eq!(rest, nova_data::sequence_core::members::NO_RELAY_SENTENCE);
    }

    /// Roles and the admin flag come from the store; Remove is never offered for oneself or an owner.
    #[test]
    fn the_view_reads_roles_and_remove_skips_me_and_owners() {
        let s = nova_data::sequence_core::Store::memory_db().unwrap();
        let ws = s.create_workspace("T", "ana").unwrap().id;
        let net = nova_data::sequence_core::members::Loopback::default();
        let inv = s.workspace_invite(&net, &ws, "ana", ME, Role::Admin).unwrap();
        s.accept_invite(&net, &inv.code, ME, "Me", &[]).unwrap();
        let v = read(&s, &ws, ME).unwrap();
        assert!(v.can_admin);
        assert_eq!(v.my_role, "Admin");
        let ana = v.members.iter().find(|m| m.id == "ana").unwrap();
        assert_eq!(ana.role, "Owner");
        assert!(!can_remove(&v, ana));
        assert!(!can_remove(&v, v.members.iter().find(|m| m.id == ME).unwrap()));
        let viewer = Member { id: "cy".into(), name: "Cy".into(), role: "Viewer".into(), agents: 0, key: None };
        assert!(can_remove(&v, &viewer));
        assert!(read(&s, "nope", ME).is_err());
    }

    /// The sample drawn as `sharing` stages it, at the app's size, with no store.
    fn staged(sharing: Sharing, cx: &mut TestAppContext) -> &mut gpui::VisualTestContext {
        cx.update(nova_kit::theme::init);
        stage_sharing(sharing);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Page("team".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(900.)));
        vcx.run_until_parked();
        vcx
    }

    /// The words every label drew in one frame.
    fn drawn(vcx: &mut gpui::VisualTestContext) -> Vec<String> {
        vcx.run_until_parked();
        vcx.update(|w, cx| {
            w.refresh();
            let ((), words) = nova_kit::typeface::words_in(|| w.draw(cx).clear(cx));
            words.into_iter().map(|s| s.to_string()).collect()
        })
    }

    /// Contract change (one Invite): an open invite is a row of the member list, not of a second section. Before the
    /// first share the notice shows under the members; each open invite reads its `ws_sentence` with Withdraw while it
    /// can be taken back (a withdraw on its way has none); a friend with no open invite has no row, the picker offers
    /// them.
    #[gpui::test]
    fn an_open_invite_is_a_member_row_with_its_sentence_and_withdraw(cx: &mut TestAppContext) {
        let vcx = staged(Sharing::Here { shared: false, friends: vec![friend("Bo", Some("delivered")), friend("Cy", Some("withdrawing")), friend("Dee", Some("declined")), friend("Eli", None)] }, cx);
        let words = drawn(vcx).join(" ");
        for line in [WS_SHARED_NOTICE.to_string(), ws_sentence("delivered", "Bo", "", ""), ws_sentence("withdrawing", "Cy", "", "")] {
            assert!(words.contains(&line), "{line:?} in {words:?}");
        }
        assert!(vcx.debug_bounds("team-friends").is_none(), "no second invite section");
        assert!(vcx.debug_bounds("team-invited-0").is_some() && vcx.debug_bounds("team-invited-withdraw-0").is_some(), "Bo's invite, Withdraw");
        assert!(vcx.debug_bounds("team-invited-1").is_some() && vcx.debug_bounds("team-invited-withdraw-1").is_none(), "Cy's withdraw is on its way");
        assert_eq!(drawn(vcx).iter().filter(|w| *w == "Invited").count(), 1, "only Bo's is still an invite");
        assert!(vcx.debug_bounds("team-invited-2").is_none() && vcx.debug_bounds("team-invited-3").is_none(), "Dee and Eli are offered by the picker");
        assert!(!words.contains("Sent to"), "nothing reads as sent");
    }

    fn friend(name: &str, state: Option<&str>) -> Friend {
        Friend { key: name.into(), name: name.into(), invite: state.map(|s| ("i".to_string(), s.to_string())) }
    }

    fn click(vcx: &mut gpui::VisualTestContext, sel: &str) {
        let sel: &'static str = Box::leak(sel.to_string().into_boxed_str());
        let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
        vcx.simulate_click(b.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
    }

    /// One Invite: Team's title row opens a picker of the friends not in the workspace (an open invite is not offered
    /// again, a declined one is), then Add a friend. Picking one invites them (the sample says so); Add a friend opens
    /// its sheet.
    #[gpui::test]
    fn one_invite_offers_friends_not_in_it_then_add_a_friend(cx: &mut TestAppContext) {
        let vcx = staged(Sharing::Here { shared: true, friends: vec![friend("Bo", Some("delivered")), friend("Cy", Some("waiting")), friend("Dee", Some("declined")), friend("Eli", None)] }, cx);
        click(vcx, "team-invite");
        for (i, offered) in [(0, false), (1, false), (2, true), (3, true)] {
            let sel: &'static str = Box::leak(format!("team-invite-menu-pick-{i}").into_boxed_str());
            assert_eq!(vcx.debug_bounds(sel).is_some(), offered, "friend {i}");
        }
        assert!(vcx.debug_bounds("team-invite-menu-add").is_some(), "Add a friend ends the picker");
        click(vcx, "team-invite-menu-pick-3");
        assert!(toasts(vcx).iter().any(|t| t == "Sample team"), "picking Eli invites them: {:?}", toasts(vcx));
        click(vcx, "team-invite");
        click(vcx, "team-invite-menu-add");
        assert!(vcx.update(|_, cx| overlays::is_open("people-join-sheet", cx)), "Add friend's sheet opens");
    }

    /// The same person is one row: a chain entry already a local row (by key), or listed twice, adds nothing; this
    /// computer is never one of them. A friend who is a member gets no invite row.
    #[test]
    fn a_person_in_both_the_store_and_the_chain_is_one_member_and_never_invited() {
        let local = |id: &str| Member { id: id.into(), name: id.into(), role: "Member".into(), agents: 0, key: None };
        let mut members = vec![local(ME), local("bbbb")];
        let q = |key: &str, name: &str| nova_data::serde_json::json!({ "key": key, "name": name, "role": "member" });
        let people = [q("mmmm", "Me"), q("bbbb", "Bo"), q("cccc", "Cy"), q("cccc", "Cy again")];
        add_chain_people(&mut members, &people, "mmmm", |_, raw| raw.to_string());
        let ids: Vec<_> = members.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, [ME, "bbbb", "cccc"], "one row per person");
        assert_eq!(members[2].key.as_deref(), Some("cccc"), "a chain person is removed by key");
        assert!(!invitable(&members, "bbbb") && !invitable(&members, "cccc"), "members are not invited");
        assert!(invitable(&members, "dddd"), "control: a friend who is not in it is");
    }

    /// Every failure the core is expected to give reads as a plain sentence of its own, never the core's words.
    #[test]
    fn an_expected_failure_reads_as_a_plain_sentence() {
        let expected = [
            "consent_needed",
            "not a machine key",
            "no such workspace here",
            "no such workspace",
            "only the computer that shared the workspace invites to it",
            "another computer hosts this workspace",
            "only a friend can be invited",
            "already in the workspace",
            "too many open invites",
            "no such invite",
            "only a member who does not host it leaves a workspace",
            "not in the workspace",
            "this workspace cannot be shared",
            "this workspace is not shared",
            "this workspace is not shared that way",
            "the saved workspace invites do not read, so nothing is saved over them",
            "not connected yet: peer chats are not started",
        ];
        let mut seen = std::collections::BTreeSet::new();
        for e in expected {
            let said = plain(e);
            assert!(said.starts_with(char::is_uppercase) && said.ends_with('.'), "{e:?}: {said:?}");
            assert!(!said.to_lowercase().contains(e), "{e:?} is not shown as it is: {said:?}");
            seen.insert(said);
        }
        assert!(seen.len() >= 10, "not one catch-all: {seen:?}");
        assert_eq!(plain("database disk image is malformed"), nova_data::PLAIN_ERROR, "control: the rest as the app says it");
    }

    /// The person reads as their own name with You beside it, never the store's id ("me", what a fresh profile showed),
    /// and no Workspace card draws: the role is on their own row, and its project and repo counts were numbers nobody
    /// asked for.
    #[gpui::test]
    fn the_person_reads_as_their_name_and_no_workspace_card_draws(cx: &mut TestAppContext) {
        nova_kit::platform::set_me(Some("Jordan Lee"));
        let (mine, _) = two(cx);
        let vcx = open(format!("team/{mine}"), cx);
        let w = words(vcx);
        assert!(vcx.debug_bounds("team-member-cy").is_some(), "control: the roster draws");
        // The sidebar's footer draws the name once (before, it was the only one); the person's row is the second.
        assert_eq!(w.iter().filter(|x| *x == "Jordan Lee").count(), 2, "{w:?}");
        assert!(w.iter().any(|x| x == "You"), "{w:?}");
        assert!(w.iter().all(|x| x != ME), "the store's id is no name: {w:?}");
        for gone in ["team-role", "team-projects", "team-repos"] {
            assert!(vcx.debug_bounds(gone).is_none(), "{gone} is gone");
        }
    }

    /// Personal is never shared: one sentence and New workspace, with no Invite of any kind and no roster to manage.
    #[gpui::test]
    fn personal_says_it_is_only_yours_and_offers_a_new_workspace(cx: &mut TestAppContext) {
        let (mine, _) = two(cx);
        let personal = cx.update(|cx| nova_data::api(cx).unwrap()).store.lock().unwrap().personal_workspace().unwrap();
        let vcx = open(format!("team/{personal}"), cx);
        assert!(words(vcx).iter().any(|x| x == PERSONAL), "the sentence draws");
        assert!(vcx.debug_bounds("team-new-workspace").is_some(), "New workspace");
        assert!(vcx.debug_bounds("team-invite").is_none() && vcx.debug_bounds("team-invite-field").is_none(), "no Invite on Personal");
        assert!(vcx.debug_bounds("team-members").is_none(), "nobody to manage");
        let vcx = open(format!("team/{mine}"), cx);
        assert!(vcx.debug_bounds("team-invite").is_some(), "control: a workspace of one's own has Invite");
        assert!(vcx.debug_bounds("team-new-workspace").is_none());
    }

    /// The agents a member shares are Pilots, the app's word for them: "teammates" read as more people.
    #[test]
    fn shared_agents_are_counted_as_pilots() {
        assert_eq!(shared_words(0), None);
        assert_eq!(shared_words(1).as_deref(), Some("1 Pilot shared"));
        assert_eq!(shared_words(2).as_deref(), Some("2 Pilots shared"));
    }

    /// On a computer that joined: where it is hosted and Leave, and no Invite of any kind.
    #[gpui::test]
    fn a_joined_workspace_says_where_it_is_hosted_and_offers_leave_not_invite(cx: &mut TestAppContext) {
        let vcx = staged(Sharing::Joined { host: "Ana Ruiz".into(), leaving: false }, cx);
        assert!(drawn(vcx).join(" ").contains(&ws_sentence("hosted", "Ana Ruiz", "", "")));
        assert!(vcx.debug_bounds("team-leave").is_some(), "Leave");
        assert!(vcx.debug_bounds("team-invite").is_none() && vcx.debug_bounds("team-invite-go").is_none(), "no Invite");
        assert!(vcx.debug_bounds("team-remove-cy").is_none(), "nothing to manage on a computer that joined");
    }

    /// Settings, Members left for Team (team screens teardown, slice 3b). Its old route, from a link kept from before,
    /// opens Team of the workspace the window is in, not the first by name: with Personal, Alpha and Work, and Work
    /// current, it is Work's (its member Cy is listed), as Team, not a Settings page.
    #[gpui::test]
    fn the_old_members_route_opens_the_current_workspaces_team(cx: &mut TestAppContext) {
        use nova_data::sequence_core::members::{Loopback, Role};
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("team-old-members-route");
        let api = booted.api.clone();
        let work = {
            let s = api.store.lock().unwrap();
            s.create_workspace("Alpha", "me").unwrap();
            let work = s.create_workspace("Work", "me").unwrap().id;
            let inv = s.workspace_invite(&Loopback::default(), &work, "me", "cy", Role::Member).unwrap();
            s.accept_invite(&Loopback::default(), &inv.code, "cy", "Cy", &[]).unwrap();
            work
        };
        crate::pages::foundations::workspace::keep_current(&api, &work).unwrap();
        let names: Vec<_> = api.workspaces_list(None).unwrap().into_iter().map(|w| (w.name, w.personal)).collect();
        assert!(names.len() == 3 && names[0].0 != "Work", "the specimen lists Work after another: {names:?}");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("access".into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(900.)));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("team-invite").is_some(), "Team opens, with its Invite");
        assert!(vcx.debug_bounds("team-remove-cy").is_some(), "it is Work's Team: Cy is listed");
        assert!(vcx.debug_bounds("settings-nav").is_none(), "Team, not a Settings page");
    }

    /// The switcher's head counts the people Team lists for the workspace it is on: Work, with Cy, is "2 members".
    #[gpui::test]
    fn the_switchers_head_counts_the_people_team_lists(cx: &mut TestAppContext) {
        use nova_data::sequence_core::members::{Loopback, Role};
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("team-switcher-count");
        let api = booted.api.clone();
        let work = {
            let s = api.store.lock().unwrap();
            let work = s.create_workspace("Work", "me").unwrap().id;
            let inv = s.workspace_invite(&Loopback::default(), &work, "me", "cy", Role::Member).unwrap();
            s.accept_invite(&Loopback::default(), &inv.code, "cy", "Cy", &[]).unwrap();
            work
        };
        crate::pages::foundations::workspace::keep_current(&api, &work).unwrap();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(900.)));
        vcx.run_until_parked();
        click(vcx, "sb-workspace");
        let words = vcx.update(|w, cx| nova_kit::typeface::words_in(|| w.draw(cx).clear(cx)).1);
        assert!(words.iter().any(|w| w == "Work"), "control: the switcher is open on Work: {words:?}");
        assert!(words.iter().any(|w| w == "2 members"), "{words:?}");
    }

    /// Invite people's ask for the picker lets go where Team has no Invite: asked on Personal, it opens nothing there
    /// and nothing later on another workspace's Team. Control: asked on Work, the picker opens.
    #[gpui::test]
    fn the_ask_for_the_picker_ends_where_team_has_no_invite(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("team-pick-lets-go");
        let api = booted.api.clone();
        let personal = api.workspaces_list(None).unwrap().into_iter().find(|w| w.personal).expect("the specimen has Personal").id;
        let work = api.store.lock().unwrap().create_workspace("Work", "me").unwrap().id;
        crate::pages::foundations::workspace::keep_current(&api, &personal).unwrap();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(900.)));
        vcx.run_until_parked();
        let go = |vcx: &mut gpui::VisualTestContext, slug: String| {
            vcx.update(|w, cx| crate::pages::settings::navigate(nova_shell::Route::Page(slug.into()), w, cx));
            for _ in 0..4 {
                vcx.run_until_parked();
                vcx.update(|w, cx| w.draw(cx).clear(cx));
            }
        };
        go(vcx, format!("team/{INVITE_ARG}"));
        assert!(vcx.debug_bounds("team-personal").is_some(), "Personal's Team");
        assert!(vcx.debug_bounds("team-invite-menu-add").is_none(), "no Invite there, so no picker");
        go(vcx, format!("team/{work}"));
        assert!(vcx.debug_bounds("team-invite").is_some(), "Work's Team, with its Invite");
        assert!(vcx.debug_bounds("team-invite-menu-add").is_none(), "the ask made on Personal opens nothing here");
        crate::pages::foundations::workspace::keep_current(&api, &work).unwrap();
        go(vcx, format!("team/{INVITE_ARG}"));
        assert!(vcx.debug_bounds("team-invite-menu-add").is_some(), "control: asked on Work, the picker opens");
    }

    /// The sample's Team, as the app draws it with no back end.
    fn sample_team(cx: &mut TestAppContext) -> &mut gpui::VisualTestContext {
        cx.update(nova_kit::theme::init);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Page("team".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(900.)));
        vcx.run_until_parked();
        vcx
    }

    /// Each member's row says their runs and tokens over Usage's 30 days, from their metrics row, then the Pilots they
    /// share: Ana's and the person's numbers, and Cy, who has none.
    #[gpui::test]
    fn a_members_row_says_their_runs_and_tokens(cx: &mut TestAppContext) {
        let vcx = sample_team(cx);
        let words = drawn(vcx);
        for line in ["18 runs, 1.8M tokens, 2 Pilots shared", "9 runs, 620K tokens, 1 Pilot shared", "No runs"] {
            assert!(words.iter().any(|w| w == line), "{line:?} in {words:?}");
        }
    }

    /// A member's row opens that person on the sheet, under "Team", which goes back to the list: their runs in full,
    /// their tokens and what waits for approval. See all usage opens Settings, Usage.
    #[gpui::test]
    fn a_member_opens_on_their_own_and_team_goes_back(cx: &mut TestAppContext) {
        let vcx = sample_team(cx);
        click(vcx, "team-member-ana");
        assert!(vcx.debug_bounds("team-person").is_some() && vcx.debug_bounds("team-members").is_none(), "Ana, on her own");
        let words = drawn(vcx);
        for line in ["Team", "Ana Ruiz", "18 runs, 15 done, 2 failed", "1.8M", "1 waiting"] {
            assert!(words.iter().any(|w| w == line), "{line:?} in {words:?}");
        }
        click(vcx, "team-person-back");
        assert!(vcx.debug_bounds("team-members").is_some() && vcx.debug_bounds("team-person").is_none(), "back to the list");
        // Remove on a row is its own act: Cy stays in the list, not shown on their own. Control: Cy's row opens Cy.
        click(vcx, "team-remove-cy");
        assert!(vcx.debug_bounds("team-person").is_none(), "Remove opens no one");
        // While Remove asks, the row is the ask; Cancel gives the row back.
        click(vcx, "team-remove-cy-cancel");
        click(vcx, "team-member-cy");
        assert!(vcx.debug_bounds("team-person").is_some() && drawn(vcx).iter().any(|w| w == "No runs"), "control: Cy, with no runs");
        click(vcx, "team-person-back");
        click(vcx, "team-usage");
        for _ in 0..4 {
            vcx.run_until_parked();
            vcx.update(|w, cx| w.draw(cx).clear(cx));
        }
        assert!(vcx.debug_bounds("settings-title:Usage").is_some(), "See all usage opens Settings, Usage");
    }

    /// Team reads the runs of the workspace it shows, not the current one: on Theirs (Mine is current), Ana and the
    /// person each have a metrics row, so both read "No runs"; Mine's rows would give the person alone.
    #[gpui::test]
    fn team_reads_the_runs_of_the_workspace_it_shows(cx: &mut TestAppContext) {
        let (_mine, theirs) = two(cx);
        let vcx = open(format!("team/{theirs}"), cx);
        assert!(vcx.debug_bounds("team-member-ana").is_some(), "control: Theirs, with Ana");
        let words = drawn(vcx);
        assert_eq!(words.iter().filter(|w| *w == "No runs").count(), 2, "{words:?}");
    }

    /// A shared workspace this computer hosts, as the sample stages it: Cy is a friend in its chain.
    fn hosted(cx: &mut TestAppContext) -> &mut gpui::VisualTestContext {
        staged(Sharing::Here { shared: true, friends: vec![] }, cx)
    }

    fn drawn_sel(vcx: &mut gpui::VisualTestContext, sel: &str) -> bool {
        let sel: &'static str = Box::leak(sel.to_string().into_boxed_str());
        vcx.debug_bounds(sel).is_some()
    }

    /// The role menu: on the computer that hosts the workspace, for an admin, on anyone but the person and the owner.
    /// A friend in the chain gets Admin, Member and Remove; a member of this store's own roster only Remove (the core
    /// changes no role there). A computer that joined and a plain member get no menu.
    #[gpui::test]
    fn the_role_menu_is_offered_on_the_host_to_an_admin(cx: &mut TestAppContext) {
        let vcx = hosted(cx);
        assert!(drawn_sel(vcx, "team-role-cy"), "Cy's role is a menu");
        assert!(!drawn_sel(vcx, "team-role-ana") && !drawn_sel(vcx, "team-role-me"), "never on the owner or oneself");
        click(vcx, "team-role-cy");
        for item in ["admin", "member", "remove"] {
            assert!(drawn_sel(vcx, &format!("team-role-menu-{item}")), "{item} in the menu");
        }
    }

    /// On the person's data a member gets no menu. This store's own roster has no role change: Cy's role is words, the
    /// viewer the store calls Cy drawn as Member (Team names three roles), with Remove beside it.
    #[gpui::test]
    fn on_the_persons_data_the_roster_says_its_role_and_offers_remove_beside_it(cx: &mut TestAppContext) {
        let (mine, theirs) = two(cx);
        let vcx = open(format!("team/{theirs}"), cx);
        assert!(!drawn_sel(vcx, "team-role-ana") && !drawn_sel(vcx, "team-role-cy"), "a member gets no menu");
        let vcx = open(format!("team/{mine}"), cx);
        assert!(!drawn_sel(vcx, "team-role-cy") && drawn_sel(vcx, "team-remove-cy"), "words and Remove, no menu");
        let words = drawn(vcx);
        assert!(words.iter().any(|w| w == "Member") && !words.iter().any(|w| w == "Viewer"), "{words:?}");
    }

    #[test]
    fn team_names_three_roles() {
        for (raw, word) in [("owner", "Owner"), ("admin", "Admin"), ("member", "Member"), ("viewer", "Member"), ("technical_staff", "Member"), ("", "Member")] {
            assert_eq!(role_word(raw), word, "{raw:?}");
        }
    }

    #[gpui::test]
    fn a_joined_workspace_has_no_role_menu(cx: &mut TestAppContext) {
        let vcx = staged(Sharing::Joined { host: "Ana Ruiz".into(), leaving: false }, cx);
        assert!(!drawn_sel(vcx, "team-role-cy") && drawn_sel(vcx, "team-leave"), "words, and Leave");
    }

    /// Picking Admin goes to the core's `ws_set_role` (the sample says so), and picking the role they have does
    /// nothing. On the person's data the same press reaches the core: with peer chats not running it says why, never
    /// that it was done.
    #[gpui::test]
    fn picking_admin_asks_the_core_to_set_the_role(cx: &mut TestAppContext) {
        let vcx = hosted(cx);
        click(vcx, "team-role-cy");
        click(vcx, "team-role-menu-member");
        assert!(toasts(vcx).is_empty(), "Cy is a member already: {:?}", toasts(vcx));
        click(vcx, "team-role-cy");
        click(vcx, "team-role-menu-admin");
        assert_eq!(did(), ["set_role sample cy admin"], "Admin, for Cy's key, and nothing else");
        click(vcx, "team-role-cy");
        click(vcx, "team-role-menu-remove");
        click(vcx, "team-remove-cy-yes");
        assert_eq!(did(), ["remove sample cy"], "Remove removes, and sets no role");
    }

    /// What the sample was asked to do since the last call.
    fn did() -> Vec<String> {
        SAMPLE_DID.with(|d| std::mem::take(&mut *d.borrow_mut()))
    }

    #[gpui::test]
    fn a_role_change_on_the_persons_data_reaches_the_core(cx: &mut TestAppContext) {
        let (mine, _) = two(cx);
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        api.store.lock().unwrap().share_workspace(&mine, "ws-test").unwrap();
        let vcx = open(format!("team/{mine}"), cx);
        vcx.update(|_, cx| do_set_role(&mine, &"ab".repeat(32), "admin", cx));
        assert_eq!(toasts(vcx), ["Could not change the role"]);
    }

    /// Remove asks once, on the member's row: Remove and Cancel in place of the role. Cancel goes back with nothing
    /// done; Remove acts. Opening Team again forgets an ask left open. On the person's data the yes takes Cy out.
    #[gpui::test]
    fn remove_asks_once_on_the_row_before_it_acts(cx: &mut TestAppContext) {
        let vcx = hosted(cx);
        click(vcx, "team-role-cy");
        click(vcx, "team-role-menu-remove");
        assert!(drawn_sel(vcx, "team-remove-cy-yes") && drawn_sel(vcx, "team-remove-cy-cancel"), "the row asks");
        let line = remove_words("Cy Okafor", "Harbor");
        assert!(drawn(vcx).contains(&line), "and says what Remove does: {line:?}");
        assert!(!drawn_sel(vcx, "team-role-cy") && drawn_sel(vcx, "team-member-cy"), "Cy is still listed, asked about");
        assert!(toasts(vcx).is_empty(), "nothing done on the menu's press");
        click(vcx, "team-remove-cy-cancel");
        assert!(drawn_sel(vcx, "team-role-cy") && !drawn_sel(vcx, "team-remove-cy-yes"), "Cancel goes back");
        click(vcx, "team-role-cy");
        click(vcx, "team-role-menu-remove");
        vcx.update(|w, cx| {
            opened(cx);
            w.refresh();
        });
        vcx.run_until_parked();
        assert!(drawn_sel(vcx, "team-role-cy") && !drawn_sel(vcx, "team-remove-cy-yes"), "a new opening asks nothing");
        click(vcx, "team-role-cy");
        click(vcx, "team-role-menu-remove");
        click(vcx, "team-remove-cy-yes");
        assert_eq!(did(), ["remove sample cy"], "removed");
        assert!(!drawn_sel(vcx, "team-person"), "the yes opens no one");
    }

    #[gpui::test]
    fn the_yes_on_the_persons_data_takes_the_member_out(cx: &mut TestAppContext) {
        let (mine, _) = two(cx);
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let vcx = open(format!("team/{mine}"), cx);
        click(vcx, "team-remove-cy");
        let cy_in = || api.store.lock().unwrap().workspace_members(&mine).unwrap().iter().any(|m| m.member_id == "cy");
        assert!(cy_in(), "asked, not removed");
        click(vcx, "team-remove-cy-yes");
        assert!(!cy_in(), "the yes takes Cy out");
    }

    /// Leave asks once: Leave and Cancel in its place. Cancel goes back; Leave acts.
    #[gpui::test]
    fn leave_asks_once_before_it_acts(cx: &mut TestAppContext) {
        let vcx = staged(Sharing::Joined { host: "Ana Ruiz".into(), leaving: false }, cx);
        click(vcx, "team-leave");
        assert!(toasts(vcx).is_empty(), "nothing done on the first press");
        assert!(drawn_sel(vcx, "team-leave-yes") && drawn_sel(vcx, "team-leave-cancel"), "it asks");
        let line = leave_words("Harbor", "Ana Ruiz");
        assert!(drawn(vcx).contains(&line), "and says what Leave does: {line:?}");
        click(vcx, "team-leave-cancel");
        assert!(drawn_sel(vcx, "team-leave") && !drawn_sel(vcx, "team-leave-yes"), "Cancel goes back");
        click(vcx, "team-leave");
        click(vcx, "team-leave-yes");
        assert_eq!(did(), ["leave sample"]);
    }

    /// Inviting a friend on a computer that never accepted the peer-chats notice: the press is the yes (peer chats
    /// start here), and what is said after is about the invite, never that peer chats are off.
    #[gpui::test]
    fn inviting_a_friend_before_the_notice_accepts_it(cx: &mut TestAppContext) {
        use nova_data::seq_shell::peers::net::MemNetwork;
        use std::sync::atomic::{AtomicUsize, Ordering};
        cx.executor().allow_parking();
        let (net, starts) = (MemNetwork::new(), std::sync::Arc::new(AtomicUsize::new(0)));
        let booted = nova_data::testing::boot_temp_with("team-invite-notice", nova_data::testing::mem_peers(&net, std::sync::Arc::default(), starts.clone()));
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).expect("the person's data"));
        let ws = api.workspaces_create("Studio".into(), ME.into()).expect("a workspace").id;
        let vcx = open(format!("team/{ws}"), cx);
        assert_eq!(starts.load(Ordering::SeqCst), 0, "nothing started before the press");
        vcx.update(|_, cx| do_invite_friend(&ws, &"ab".repeat(32), cx));
        assert_eq!(starts.load(Ordering::SeqCst), 1, "the press starts peer chats");
        let said = vcx.update(|_, cx| nova_kit::overlays::layer(cx).read(cx).toast_texts_with_details());
        assert!(said.iter().all(|t| !t.contains("Peer chats are off")), "{said:?}");
    }

    /// The owner's Team tells them about a teammate still behind once the team's hand-over has ended, in one line with a
    /// press that makes them a new team code; a teammate who caught up gets no line, and with nobody behind there is no
    /// section.
    #[gpui::test]
    fn a_teammate_behind_the_moved_team_reads_one_line_and_gets_a_new_code(cx: &mut TestAppContext) {
        let (view, now) = behind_sample();
        stage_team(view.clone(), now);
        let vcx = sample_team(cx);
        let words = drawn(vcx).join(" ");
        assert!(words.contains(&behind_words("Bo Chen")), "{words:?}");
        assert!(!words.contains(&behind_words("Cy Okafor")), "Cy caught up: {words:?}");
        assert!(vcx.debug_bounds("team-behind-code-1").is_none(), "one line");
        let _ = did();
        click(vcx, "team-behind-code-0");
        assert_eq!(did(), vec!["team code member".to_string()]);

        let mut caught = view;
        caught["people"][1]["caught_up"] = true.into();
        stage_team(caught, now);
        let vcx = sample_team(cx);
        assert!(drawn(vcx).iter().all(|w| !w.contains("hasn't caught up")));
        assert!(vcx.debug_bounds("team-behind").is_none(), "nobody behind, no section");
    }
}
