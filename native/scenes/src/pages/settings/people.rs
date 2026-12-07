//! People (peer chats): the friend-code invite flow, the code a friend gave you, what waits for your yes, and the
//! chats this machine is in. The peer node starts on the first read after the notice is accepted (`nova_data::peers`
//! / `accept_peers`); until then the page is the notice alone.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, AppContext, Div, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Window};
use nova_data::peers::{self, Chat, Code, Invitation, Join, Leads, Person, Preview};
use nova_data::seq_shell::peers::devices::DeviceJoin;
use nova_data::seq_shell::peers::host::ON_HOST;
use nova_data::seq_shell::peers::views;
use nova_data::seq_shell::peers::ws_invites::{ws_sentence, WS_SHARED_NOTICE};
use nova_data::{AppEvent, Peers};
use nova_kit::controls::{dialog, Button, ButtonKind, PillSize, TextField, Toggle};
use nova_kit::overlays::{self, Toast};
use nova_kit::typeface::{label, mono, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_4, sp_5, sp_6, sp_7, sp_8};
use nova_shell::Route;

use super::ui::{brand, row, open_section, status_dot};
use super::navigate;

/// The page's kept state: what it last read, the code it just made, the field for a friend's code.
#[derive(Default)]
pub struct State {
    read: bool,
    consent: bool,
    people: nova_data::peers::People,
    joins: Vec<Join>,
    invitations: Vec<Invitation>,
    ws: Vec<WsAsk>,
    chats: Vec<Chat>,
    code: Option<Code>,
    auto_accept: bool,
    field: Option<Entity<TextField>>,
    relay: Option<Relay>,
    /// Advanced is open: the relay and card plumbing.
    advanced: bool,
    _follow: Option<Entity<Follow>>,
}

struct Follow;

/// The Relay section's two fields: where the relay is, and a pasted card to add as a contact.
#[derive(Clone)]
struct Relay {
    url: Entity<TextField>,
    card: Entity<TextField>,
}

/// How wide a Relay field stands in its row.
const RELAY_FIELD_W: f32 = 280.0;

impl gpui::Global for State {}

fn state(cx: &mut App) -> &mut State {
    if !cx.has_global::<State>() {
        let follow = nova_data::bus(cx).map(|bus| {
            cx.new(|cx| {
                cx.subscribe(&bus, |_, _, ev: &AppEvent, cx| {
                    if peers::moves(&ev.topic) && cx.has_global::<State>() {
                        cx.global_mut::<State>().read = false;
                        cx.refresh_windows();
                    }
                })
                .detach();
                Follow
            })
        });
        cx.set_global(State { _follow: follow, ..Default::default() });
    }
    cx.global_mut::<State>()
}

/// The node, started once the person has accepted the notice (this page is what asks for it).
fn node(cx: &mut App) -> Option<Peers> {
    nova_data::peers(cx)
}

/// The page's lists, read once and again on a peer event or after a page action.
fn read(cx: &mut App) {
    if state(cx).read {
        return;
    }
    let (people, joins, invitations, chats, consent) = match node(cx) {
        Some(p) => (
            peers::people(&p),
            peers::joins(&p),
            peers::invitations(&p),
            nova_data::data_dir(cx).map(|d| peers::chats(&d, &p)).unwrap_or_default(),
            peers::consented(&p),
        ),
        None => Default::default(),
    };
    let joins = settle_known(node(cx).as_ref(), joins, &people.friends);
    let ws = if node(cx).is_some() { ws_asks(cx) } else { Vec::new() };
    let s = state(cx);
    s.read = true;
    s.consent = consent;
    s.people = people;
    s.joins = joins;
    s.invitations = invitations;
    s.ws = ws;
    s.chats = chats;
}

/// A workspace a friend invited this computer to, as `ws_invites` lists it: `state` is "pending" (waiting for an
/// answer), "joining" (said yes, the host's computer has not confirmed) or "withdrawn" (the host took it back).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WsAsk {
    pub id: String,
    pub from: String,
    pub friend: String,
    pub workspace: String,
    pub role: String,
    pub state: String,
}

fn ws_asks(cx: &mut App) -> Vec<WsAsk> {
    let v = nova_data::api(cx).and_then(|a| a.ws_invites().ok()).unwrap_or_default();
    ws_asks_in(&v)
}

/// The workspace invites this computer was sent, from `ws_invites`' answer.
pub fn ws_asks_in(v: &nova_data::serde_json::Value) -> Vec<WsAsk> {
    let rows = v["received"].as_array().into_iter().flatten();
    rows.map(|i| {
        let s = |k: &str| i[k].as_str().unwrap_or_default().to_string();
        WsAsk { id: s("id"), from: s("from"), friend: s("friend"), workspace: s("name"), role: s("role"), state: s("state") }
    })
    .collect()
}

/// Answer a workspace invite: `Some(true)` joins, `Some(false)` declines; `None` dismisses one already withdrawn. The
/// scenes' sample (no node) takes the answer on the row.
fn ws_answer(id: &str, yes: Option<bool>, cx: &mut App) {
    let Some(api) = nova_data::api(cx).filter(|_| node(cx).is_some()) else {
        let s = state(cx);
        match yes {
            Some(true) => s.ws.iter_mut().filter(|a| a.id == id).for_each(|a| a.state = "joining".into()),
            _ => s.ws.retain(|a| a.id != id),
        }
        cx.refresh_windows();
        return publish_requests(cx);
    };
    let done = match yes {
        Some(yes) => ws_reply(&api, id, yes, cx),
        None => api.ws_decline(id.into()).map(drop).map_err(gone),
    };
    // A refused answer rereads too, so the row of an invite the core no longer holds goes.
    if let Err(e) = done {
        fail(e, cx);
    }
    forget(cx);
    publish_requests(cx);
}

/// What a Join or Decline says when the core no longer holds that invite open: it lapsed, was answered, or was taken
/// back.
pub const WS_GONE: &str = "That invite is no longer open.";

/// Join or decline workspace invite `id`, wherever it is answered (People, the inbox, Home). The friend's own yes is
/// the whole answer: on a computer that has not accepted the peer-chats notice, it accepts it too, and nothing more is
/// asked.
pub fn ws_reply(api: &nova_data::Api, id: &str, yes: bool, cx: &mut App) -> Result<(), String> {
    match yes {
        true => match accept_first(cx).and_then(|()| api.ws_join(id.into()).map_err(gone))? {
            true => Ok(()),
            // The core refuses a yes already given too: a second press while the join goes through stays quiet.
            false if joining(api, id) => Ok(()),
            false => Err(WS_GONE.into()),
        },
        false => api.ws_decline(id.into()).map(drop).map_err(gone),
    }
}

/// The core's word for an invite it no longer holds, as the person reads it.
fn gone(e: String) -> String {
    if e == "no such invite" { WS_GONE.into() } else { e }
}

/// Whether this computer already said yes to invite `id` and waits for the host's computer.
fn joining(api: &nova_data::Api, id: &str) -> bool {
    let v = api.ws_invites().unwrap_or_default();
    ws_asks_in(&v).iter().any(|a| a.id == id && a.state == "joining")
}

/// A press that needs peer chats is the yes to their notice on a computer that has not given it (peer chats start,
/// or a running node records the yes); nothing more is asked.
pub fn accept_first(cx: &mut App) -> Result<(), String> {
    match node(cx) {
        Some(p) if peers::consented(&p) => Ok(()),
        _ => nova_data::accept_peers(cx).map(drop),
    }
}

/// One workspace invite in Needs you: the ask and its line wrap (never cut), the friend's disc before them. Waiting
/// for an answer, the line is the shared-workspace notice, said before the yes, and Decline and Accept follow; joining
/// says it waits for the host's computer, with nothing to press; withdrawn says so, with Dismiss.
fn ws_ask_el(i: usize, a: &WsAsk, cx: &App) -> AnyElement {
    let t = cx.theme();
    let sel = format!("ws-{i}");
    let disc = nova_kit::marks::person_disc(crate::chat::add::initials(&a.friend), crate::people::fill(&a.from), AVATAR, SharedString::from(format!("{sel}-lead")));
    let line = match a.state.as_str() {
        "joining" => ws_sentence("joining", &a.friend, "", ""),
        "withdrawn" => ws_sentence("withdrawn_here", &a.friend, "", ""),
        _ => WS_SHARED_NOTICE.into(),
    };
    let ask = ws_sentence("pending", &a.friend, &a.workspace, &a.role);
    let line_sel = format!("{sel}-line");
    let pill = |end: &str, text: &'static str, main: bool, yes: Option<bool>| {
        let (id, invite) = (format!("{sel}-{end}"), a.id.clone());
        let b = Button::decision(gpui::ElementId::Name(id.clone().into()), text, main).in_list().on_click(move |_, _, cx| ws_answer(&invite, yes, cx));
        div().debug_selector(move || id.clone()).child(b).into_any_element()
    };
    let pills: Vec<AnyElement> = match a.state.as_str() {
        "pending" => vec![pill("no", "Decline", false, Some(false)), pill("yes", "Accept", true, Some(true))],
        "withdrawn" => {
            let (id, invite) = (format!("{sel}-dismiss"), a.id.clone());
            let b = Button::quiet_text(gpui::ElementId::Name(id.clone().into()), "Dismiss").on_click(move |_, _, cx| ws_answer(&invite, None, cx));
            vec![div().debug_selector(move || id.clone()).child(b).into_any_element()]
        }
        _ => Vec::new(),
    };
    let stacked = super::card_w(super::Sub::People) < STACK_BELOW;
    let strip = (!pills.is_empty()).then(|| div().flex().items_center().gap(u(sp_5)).flex_none().children(pills));
    let text = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(u(nova_kit::controls::card::DETAIL_GAP))
        .child(label(ask, Role::BODY, t.text1).whitespace_normal())
        .child(label(line, super::ui::ROW_DETAIL, t.text2).whitespace_normal().debug_selector(move || line_sel));
    let (text, right) = if stacked { (text.children(strip.map(|p| div().pt(u(sp_4)).child(p))), None) } else { (text, strip) };
    div()
        .debug_selector(move || sel)
        .min_h(u(NEEDS_H))
        .px(u(super::ui::ROW_PAD))
        .py(u(sp_6))
        .flex()
        .items_center()
        .gap(u(sp_6))
        .child(disc)
        .child(text)
        .children(right)
        .into_any_element()
}

fn forget(cx: &mut App) {
    state(cx).read = false;
    cx.refresh_windows();
}

/// The Relay fields, made once and seeded with the stored URL on the person's data (the sample has none).
fn relay(cx: &mut App) -> Relay {
    if let Some(r) = state(cx).relay.clone() {
        return r;
    }
    let url = nova_data::api(cx).and_then(|a| a.relay_url().ok().flatten()).unwrap_or_default();
    let field = |hint: &'static str, cx: &mut App| cx.new(|cx| TextField::new(hint, Role::BODY, cx));
    let r = Relay { url: field("https://", cx), card: field("Paste a card", cx) };
    r.url.update(cx, |f, cx| f.set_text(url, cx));
    state(cx).relay = Some(r.clone());
    r
}

fn bad(e: impl Into<SharedString>, detail: impl Into<SharedString>, cx: &mut App) {
    overlays::toast(Toast::error(e).detail(detail), cx);
}

/// Save the relay URL (blank clears it). The core refuses anything but https or loopback, in a plain string.
fn save_url(cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    let text = relay(cx).url.read(cx).text().trim().to_string();
    match api.relay_set_url((!text.is_empty()).then_some(text)) {
        Ok(()) => overlays::toast(Toast::done("Saved"), cx),
        Err(e) => bad("Could not save the relay URL", e, cx),
    }
}

/// Copy this person's card as compact JSON.
fn copy_card(cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    match api.relay_card() {
        Ok(card) => {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(card.to_string()));
            overlays::toast(Toast::done("Copied"), cx);
        }
        Err(e) => bad("Could not make your card", e, cx),
    }
}

/// Add the pasted card as a contact; the field clears on success.
fn add_contact(cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    let field = relay(cx).card;
    let text = field.read(cx).text().to_string();
    let card = match crate::json_from_str(&text) {
        Ok(c) => c,
        Err(_) => return bad("Could not add the contact", "That is not a card.", cx),
    };
    match api.relay_add_contact(card) {
        Ok(_) => {
            field.update(cx, |f, cx| f.set_text("", cx));
            overlays::toast(Toast::done("Contact added"), cx);
        }
        Err(e) => bad("Could not add the contact", e, cx),
    }
}

/// Take what the relay holds. The request waits on the network, so it runs off the window's thread.
fn check_relay(cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    let job = cx.background_executor().spawn(async move { api.relay_poll() });
    cx.spawn(async move |cx| {
        let r = job.await;
        cx.update(|cx| {
            match r {
                Ok(0) => overlays::toast(Toast::done("Nothing new"), cx),
                Ok(n) => overlays::toast(Toast::done(format!("{n} new")), cx),
                Err(e) => bad("Could not check the relay", e, cx),
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Relay: where it is, this person's card to hand over, a card to add, and a check for what waits.
fn relay_section(cx: &mut App) -> Div {
    let r = relay(cx);
    let field = |f: &Entity<TextField>, sel: &'static str, cx: &App| div().debug_selector(move || sel.into()).flex_1().min_w_0().max_w(u(RELAY_FIELD_W)).child(nova_kit::controls::pill_host_h(f, None, nova_kit::units::sp_14, false, cx));
    let pill = |id: &'static str, text: &'static str, f: fn(&mut App)| div().debug_selector(move || id.into()).flex_none().child(Button::setting(id, text, ButtonKind::Secondary).on_click(move |_, _, cx| f(cx)));
    open_section("Relay", None, cx)
        .debug_selector(|| "people-relay".into())
        .child(row("relay-url", "Relay URL").flush().fill().right(field(&r.url, "relay-url-field", cx)).right(pill("relay-save", "Save", save_url)))
        .child(row("relay-card", "My card").flush().right(pill("relay-copy", "Copy", copy_card)))
        .child(row("relay-add", "Add contact").flush().fill().right(field(&r.card, "relay-add-field", cx)).right(pill("relay-add-go", "Add", add_contact)))
        .child(row("relay-check", "Check relay").flush().right(pill("relay-poll", "Check", check_relay)).last(true))
}

/// Advanced, closed until asked for: the relay URL, your card and a pasted one, and Check relay. Adding a friend never
/// needs them (Add friend and Create a code do), so they wait behind one quiet line.
fn advanced(cx: &mut App) -> Div {
    let open = state(cx).advanced;
    // A disclosure, not a heading: the words say it opens and the chevron turns.
    let ink = cx.theme().text2;
    let toggle = Button::quiet_text("people-advanced-b", if open { "Hide advanced" } else { "Show advanced" }).on_click(|_, _, cx| {
        let s = state(cx);
        s.advanced = !s.advanced;
        super::state::redraw(cx);
    });
    let chevron = div().debug_selector(move || format!("people-advanced-chevron:{}", if open { "down" } else { "right" })).child(nova_kit::icons::turned(nova_kit::icons::icon("chevron-right", 12., ink), if open { 90. } else { 0. }));
    let line = div().debug_selector(|| "people-advanced".into()).flex().items_center().gap(u(sp_4)).child(toggle).child(chevron);
    let col = div().flex().flex_col().gap(u(sp_5)).child(line);
    if open { col.child(relay_section(cx)) } else { col }
}

/// Make a friend code and show it. With another computer as the host the code is a round trip to it, asked off the
/// window's thread and shown when it comes.
fn make_code(api: std::sync::Arc<nova_data::Api>, p: Peers, cx: &mut App) {
    let auto = state(cx).auto_accept;
    let shown = |made: Result<Code, String>, cx: &mut App| {
        match made {
            Ok(c) => state(cx).code = Some(c),
            Err(e) => fail(e, cx),
        }
        super::state::redraw(cx);
    };
    if !api.devices_from_host() {
        return shown(peers::invite_friend(&api, &p, auto), cx);
    }
    let task = cx.background_executor().spawn(async move { peers::invite_friend(&api, &p, auto) });
    cx.spawn(async move |cx| {
        let made = task.await;
        cx.update(|cx| shown(made, cx));
    })
    .detach();
}

fn fail(e: impl Into<String>, cx: &mut App) {
    crate::pages::home::backend::fail(e, cx);
}

/// Join with a code at a door (805): its preview first, who made it and where it leads, in the kit's confirm sheet; the
/// yes joins exactly that. `device` is the door: Settings > Devices links computers, People joins the rest, and a code
/// for the other door is refused in one line. Each step travels to the maker's app (up to 30 s), so it runs on the
/// seq-shell runtime and lands on the page.
pub(crate) fn join(p: Peers, code: String, device: bool, window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    let job = nova_data::seq_shell::rt::spawn({
        let p = p.clone();
        async move { peers::preview(p, code).await }
    });
    cx.spawn(async move |cx| {
        let r = job.await;
        cx.update(|cx| match r {
            Ok(Ok(seen)) if matches!(seen.leads, Leads::Device { .. }) != device => fail(if device { peers::NOT_A_DEVICE_CODE } else { peers::A_DEVICE_CODE }, cx),
            Ok(Ok(seen)) => {
                let _ = handle.update(cx, |_, w, cx| sheet(seen, move |seen, cx| answer(p.clone(), seen, device, cx), w, cx));
            }
            Ok(Err(e)) => fail(e, cx),
            Err(e) => fail(e.to_string(), cx),
        });
    })
    .detach();
}

/// A code's preview in a sheet: where it leads as the title, then whose key made it and the key itself ([`who_sheet`]),
/// Cancel and Join. A computer's is the kit's confirm sheet with the pairing number the other computer shows, and Connect.
fn sheet(seen: Preview, on_yes: impl Fn(Preview, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let title = match &seen.leads {
        Leads::Friend => return friend_sheet(seen, on_yes, window, cx),
        Leads::Chat(to) | Leads::Team(to) => format!("{} invites you to {to}", seen.maker),
        Leads::Device { name, pair_number } => {
            let (title, line) = device_preview_words(name, pair_number);
            // Over the Settings sheet, not in its place: the yes lands back on Devices, where the wait is shown.
            return overlays::context::confirm_over("devices-preview", title, Some(line.into()), "Link", false, move |_, cx| on_yes(seen.clone(), cx), window, cx);
        }
    };
    let (key, fingerprint) = (seen.key.clone(), seen.fingerprint.clone());
    who_sheet("people-preview", title, &key, &fingerprint, "Join", move |_, cx| on_yes(seen.clone(), cx), window, cx);
}

/// A computer's preview in words: which computer this one links to, and the number that computer will show.
pub(super) fn device_preview_words(name: &str, number: &str) -> (String, String) {
    (format!("Link to {name}?"), format!("It will show {number}."))
}

/// Whose key this is (839), from the key and never from the name: the name saved here for a friend's key, then for a
/// teammate's (someone in your workspace is no stranger), or no one at all, which is the caution (a stranger can pick
/// any name, a friend's included).
fn standing(key: &str, friends: &[Person], mates: &[Person]) -> (String, bool) {
    let known = |ps: &[Person]| ps.iter().find(|f| !key.is_empty() && f.key == key).map(|f| f.name.clone());
    match (known(friends), known(mates)) {
        (Some(name), _) => (format!("Your friend {name}"), false),
        (None, Some(name)) => (format!("In your workspace: {name}"), false),
        (None, None) => (STRANGER.into(), true),
    }
}

/// The caution's words, in the sheet and at the head of a Needs you row's line.
const STRANGER: &str = "Not one of your friends";

/// A key's fingerprint under its label, whole in a sheet and [`short`] on a row.
fn key_line(fingerprint: &str) -> String {
    format!("Key {fingerprint}")
}

/// The short key in the Add friend sheet's line: "Key" and the fingerprint's first two groups; the whole one is its
/// tooltip.
pub(super) fn short_key(fingerprint: &str) -> String {
    key_line(&fingerprint.split_whitespace().take(2).collect::<Vec<_>>().join(" "))
}

/// The standing line's colour: the kit's caution tone for a stranger, the quiet line for a friend.
fn tone(caution: bool, t: &nova_kit::Theme) -> gpui::Hsla {
    if caution { t.warn } else { t.text2 }
}

/// The kit's confirm sheet with one more line (839): the title, whose key asks ([`standing`], in its [`tone`]), the
/// labelled key, Cancel and the action. Enter runs the action for a known key only: under the caution the action is a
/// quiet pill and takes a click, so a stranger is never the default. Escape cancels. No fingerprint (an invitation
/// saved before its key was kept), no key line.
#[allow(clippy::too_many_arguments)]
fn who_sheet(id: &'static str, title: String, key: &str, fingerprint: &str, action: &'static str, on_yes: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let people = &state(cx).people;
    let ((who, caution), keyed, key) = (standing(key, &people.friends, &people.teammates), !fingerprint.is_empty(), key_line(fingerprint));
    let yes: Answer = std::rc::Rc::new(on_yes);
    let key_yes = yes.clone();
    let o = overlays::Overlay::sheet(id, 160., dialog::NARROW, move |_, cx| {
        let (t, yes) = (cx.theme(), yes.clone());
        let (who_sel, key_sel) = (format!("{id}-{}:{who}", if caution { "caution" } else { "friend" }), format!("{id}-key:{key}"));
        let cancel = nova_kit::controls::card::quiet(SharedString::from(format!("{id}-cancel")), "Cancel").on_click(|_, w, cx| overlays::close(w, cx));
        let ok = Button::new(SharedString::from(format!("{id}-ok")), if caution { ButtonKind::Quiet } else { ButtonKind::Primary }).label(action).size(PillSize::Medium).on_click(move |_, w, cx| {
            overlays::close(w, cx);
            yes(w, cx)
        });
        let body = dialog::body()
            .child(label(who.clone(), Role::SECONDARY, tone(caution, t)).debug_selector(move || who_sel))
            .when(keyed, |d| d.child(label(key.clone(), Role::SECONDARY, t.text2).debug_selector(move || key_sel)));
        let foot = dialog::foot(&format!("{id}-foot"), [(format!("{id}-cancel"), cancel)], Some((format!("{id}-ok"), ok)));
        dialog::shell(id, title.clone(), None, body, foot, cx).into_any_element()
    })
    .on_key(move |ev, w, cx| {
        let enter = ev.keystroke.key == "enter";
        if enter && !caution {
            overlays::close(w, cx);
            key_yes(w, cx);
        }
        enter
    });
    overlays::open(o, window, cx);
}

/// "Ana Kim (@ana-kim)" as the GitHub preview names its maker: the name, and the login when there is one.
fn name_and_login(maker: &str) -> (String, Option<String>) {
    match maker.strip_suffix(')').and_then(|m| m.rsplit_once(" (@")) {
        Some((name, login)) => (name.to_string(), Some(format!("@{login}"))),
        None => (maker.to_string(), None),
    }
}

/// Add friend's sheet, the kit's confirm dialog (`overlays::context::confirm`): the title with its close, the person
/// (their face, name, and @login with the short key, whose tooltip is the whole key), and one Add at the card pill's
/// size. Adding someone
/// they chose is no warning, so there is no caution line; a key that is a friend already says so, quietly. Enter adds;
/// Escape or the close cancels.
fn friend_sheet(seen: Preview, on_yes: impl Fn(Preview, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    use nova_kit::overlays::tooltip::KitTooltip;
    use nova_kit::units::{sp_3, sp_5};
    const ID: &str = "people-preview";
    let (name, login) = name_and_login(&seen.maker);
    let name = nova_data::seq_shell::peers::views::isolate(&name).to_string();
    let already = state(cx).people.friends.iter().any(|f| !seen.key.is_empty() && f.key == seen.key);
    let sub = if already { Some("Already your friend".to_string()) } else { login };
    let initials: String = name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).take(2).collect::<String>().to_uppercase();
    let fill = crate::people::fill(&seen.key);
    let key = (!seen.fingerprint.is_empty()).then(|| (short_key(&seen.fingerprint), key_line(&seen.fingerprint)));
    let yes: std::rc::Rc<dyn Fn(&mut App)> = std::rc::Rc::new(move |cx| on_yes(seen.clone(), cx));
    let key_yes = yes.clone();
    let o = overlays::Overlay::sheet(ID, 160., dialog::NARROW, move |_, cx| {
        let (t, yes) = (cx.theme(), yes.clone());
        let ok = Button::new(SharedString::from(format!("{ID}-ok")), ButtonKind::Primary).label("Add").size(PillSize::Medium).on_click(move |_, w, cx| {
            overlays::close(w, cx);
            yes(cx)
        });
        let key = key.clone().map(|(short, whole)| div().id(SharedString::from(format!("{ID}-key-tip"))).debug_selector(|| format!("{ID}-key")).kit_tooltip(whole).child(label(short, Role::SECONDARY, t.text2)));
        let detail = (sub.is_some() || key.is_some()).then(|| {
            div().flex().items_center().gap(u(sp_3)).children(sub.clone().map(|s| label(s, Role::SECONDARY, t.text2).debug_selector(|| format!("{ID}-login")))).children(key)
        });
        let who = nova_kit::controls::card::title_detail(label(name.clone(), Role::BODY, t.text1).debug_selector(|| format!("{ID}-name")), detail).min_w_0();
        let person = div()
            .flex()
            .items_center()
            .gap(u(sp_5))
            .child(div().flex_none().debug_selector(|| format!("{ID}-avatar")).child(nova_kit::controls::avatar(initials.clone(), 36., fill)))
            .child(who);
        dialog::shell(ID, ADD_FRIEND, None, dialog::body().child(person), dialog::foot(&format!("{ID}-foot"), [], Some((format!("{ID}-ok"), ok))), cx).into_any_element()
    })
    .on_key(move |ev, w, cx| {
        let enter = ev.keystroke.key == "enter";
        if enter {
            overlays::close(w, cx);
            key_yes(cx);
        }
        enter
    });
    overlays::open(o, window, cx);
}

/// The scenes' previews (805): a workspace's on People, a computer's with its pairing number on Devices.
pub fn sample_preview(device: bool, window: &mut Window, cx: &mut App) {
    let leads = match device {
        true => Leads::Device { name: "Studio".into(), pair_number: "8c41 07e2 d95a 3b16 f0c8 2e77".into() },
        false => Leads::Team("Naid Labs".into()),
    };
    let seen = Preview { code: String::new(), maker: "Ana Kim".into(), key: String::new(), fingerprint: "3f2a 9c01 77de 0b4e 51aa c2f0".into(), leads, expires_at: 0 };
    sheet(seen, |_, _| {}, window, cx);
}

/// The scenes' stranger's invitation with its sheet open (839): the caution, the inviter's key, the quiet Accept.
pub fn sample_ask(window: &mut Window, cx: &mut App) {
    stage_asks(cx);
    let inv = state(cx).invitations[0].clone();
    who_sheet("people-ask", invitation_words(&inv).0, &inv.by_key, &peers::fingerprint(&inv.by_key), "Accept", |_, _| {}, window, cx);
}

/// The scenes' inbox: the staged asks listed for the sidebar, and the inbox open over its needs-you line.
pub fn sample_inbox(window: &mut Window, cx: &mut App) {
    stage_asks(cx);
    publish_requests(cx);
    let h = nova_kit::overlays::root_size().1;
    nova_shell::sidebar::open_inbox(nova_kit::overlays::Rect::new(10., h - 76., 240., 26.), window, cx);
}

/// The person's yes to a preview: the join's answer lands as a toast; a computer's name and pairing number stay on
/// Devices while its yes waits.
fn answer(p: Peers, seen: Preview, device: bool, cx: &mut App) {
    let job = nova_data::seq_shell::rt::spawn({
        let seen = seen.clone();
        async move { peers::join_with_code(p, seen, device).await }
    });
    cx.spawn(async move |cx| {
        let r = job.await;
        cx.update(|cx| {
            match r {
                Ok(Ok(v)) => {
                    let (reply, why) = peers::join_reply(&v);
                    let why = why.as_str();
                    let toast = match reply.as_str() {
                        "accepted" => Some(Toast::done("You are in.")),
                        // A computer's wait is its row on Devices, which stays open under the sheet.
                        "pending" if device => None,
                        "pending" => Some(Toast::done("Waiting for their yes.")),
                        // A device's refusal is its row on Devices, in plain words (840).
                        _ if device => None,
                        _ => Some(Toast::error(peers::code_refusal(why))),
                    };
                    if let Some(toast) = toast {
                        overlays::toast(toast, cx);
                    }
                    match (reply.as_str(), seen.leads) {
                        ("accepted", _) => forget(cx),
                        ("pending", Leads::Device { name, pair_number }) => super::where_::waiting_on(name, pair_number, seen.expires_at, cx),
                        ("refused", Leads::Device { name, .. }) => super::where_::ended(peers::device_refusal(why, &name), name, cx),
                        _ => {}
                    }
                }
                Ok(Err(e)) => fail(e, cx),
                Err(e) => fail(e.to_string(), cx),
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// A person's row: their initials disc, name, status and fingerprint, with an optional action on the right.
fn person_row(sel: String, f: &Person, right: Option<AnyElement>, cx: &App) -> AnyElement {
    let initials = crate::chat::add::initials(&f.name);
    let sub = person_sub(f);
    let r = row(gpui::ElementId::Name(sel.clone().into()), f.name.clone()).flush()
        .lead(nova_kit::marks::person_disc(initials, crate::people::fill(&f.key), AVATAR, SharedString::from(format!("{sel}-lead"))), 16., ASK_TEXT_X)
        .height(NEEDS_H)
        .role(Role::BODY)
        .sub(sub)
        .right(status_dot(f.online, cx))
        .when_some(right, |r, e| r.right(e))
        .last(true)
        .on_click({
            let f = f.clone();
            move |_, w, cx| details(&f, w, cx)
        });
    div().debug_selector(move || sel.clone()).child(r).into_any_element()
}

/// A person's second line: their status in words. Online is said once, by the row's right-hand mark
/// ([`status_dot`]); "Offline" only when they are away with no status, where the mark shows nothing. Their key's
/// fingerprint is never on the row; the row's details sheet has it ([`details`]).
fn person_sub(f: &Person) -> String {
    match (f.online, f.status.trim()) {
        (_, s) if !s.is_empty() => {
            let mut c = s.chars();
            c.next().map(|h| h.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
        (false, _) => "Offline".into(),
        (true, _) => String::new(),
    }
}

/// A person's details, where their key is checked: whose key it is and the whole fingerprint, and Message.
fn details(f: &Person, window: &mut Window, cx: &mut App) {
    let (key, name) = (f.key.clone(), f.name.clone());
    who_sheet("person-details", f.name.clone(), &f.key, &f.fingerprint, MESSAGE, move |w, cx| message(&key, &name, w, cx), window, cx);
}

/// What a friend's or teammate's row says to open your chat with them.
pub const MESSAGE: &str = "Message";

/// Open the chat that is only you and the person whose machine key is `key`; with none yet, start one: a chat hosted
/// here under their name with them invited, where they show as invited until they accept.
pub fn message(key: &str, name: &str, window: &mut Window, cx: &mut App) {
    let chat = crate::pages::chat::person_chat(key, cx).map(Ok).or_else(|| {
        let (api, p) = (nova_data::api(cx)?, node(cx)?);
        Some(peers::start_chat(&api, &p, key, name))
    });
    match chat {
        Some(Ok(_id)) => {
            forget(cx);
            // The chat lives with the person: their People row opens it and lights.
            navigate(Route::Dm(crate::real::person_key(key).into()), window, cx)
        }
        Some(Err(e)) => fail(e, cx),
        None => {}
    }
}

fn message_button(sel: String, f: &Person) -> Div {
    let (key, name) = (f.key.clone(), f.name.clone());
    let id = gpui::ElementId::Name(sel.clone().into());
    div().debug_selector(move || sel.clone()).child(Button::setting(id, MESSAGE, nova_kit::controls::ButtonKind::Secondary).on_click(move |_, w, cx| {
        cx.stop_propagation();
        message(&key, &name, w, cx)
    }))
}

/// The peer-chats notice, one line under Add friend until its first press accepts it (the same words Devices shows).
fn notice(cx: &App) -> Div {
    let t = cx.theme();
    let text = label(nova_data::seq_shell::peers::RISK_NOTICE, Role::SECONDARY, t.text2).whitespace_normal().debug_selector(|| "people-notice-text".into());
    div().px(u(sp_7)).py(u(sp_6)).child(text)
}

/// What a chat row says under its title: where it runs, for a chat moved from here to another of this person's
/// computers (named as `devices`, key and name, names them), else its host link state.
fn chat_sub(c: &Chat, devices: &[(String, String)]) -> String {
    if !c.moved_to.is_empty() {
        let name = devices.iter().find(|(k, _)| *k == c.moved_to).map(|(_, n)| views::isolate(&views::clean_name(n, "Unnamed", 32)));
        return format!("Runs on {}", name.as_deref().unwrap_or("another computer"));
    }
    if c.role == "host" { format!("Hosted here, {}", c.link) } else { c.link.clone() }
}

/// A chat row: its title, host link state, chevron into the thread.
fn chat_row(i: usize, c: &Chat, devices: &[(String, String)], cx: &App) -> AnyElement {
    let key = crate::chat::peer::key_of(&c.chat_id);
    let sub = chat_sub(c, devices);
    div()
        .debug_selector(move || format!("peer-chat-{i}"))
        .child(
            row(gpui::ElementId::Name(format!("peer-chat-row-{i}").into()), c.title.clone()).flush()
                .lead(brand("laptop", 15., cx), 15., 40.)
                .role(Role::BODY)
                .sub(sub)
                .chevron()
                .last(true)
                .on_click(move |_, w, cx| navigate(Route::Channel(key.clone().into()), w, cx)),
        )
        .into_any_element()
}

/// A row that asks for a yes, in People's Needs you and on Devices: two lines with the 28 px row pills (grok-ref section 5).
pub const NEEDS_H: f32 = 56.0;

/// A Needs-you row's answers left to right: the quiet Decline, then Accept at the right edge, filled for a known key
/// and quiet for a stranger's (839).
const ANSWERS: [(&str, &str, bool); 2] = [("no", "Decline", false), ("yes", "Accept", true)];

/// A card narrower than this stacks an ask's age and pills under its two lines (839: People at 720 px), so the ask is
/// read whole and both answers stay.
const STACK_BELOW: f32 = 560.0;

/// Where an ask's text starts, right of its 28 px disc; the stacked strip's age starts there too. A friend's row
/// starts its text here too, so People has one avatar size and one text edge.
const ASK_TEXT_X: f32 = 56.0;

/// A person's disc on every People row, an ask's and a friend's alike, the sidebar People rows' size.
const AVATAR: f32 = 28.0;

/// What leads an ask: the asker's disc, or a room invitation's room icon; each says whether the key is known (839).
enum Lead<'a> {
    Person(&'a str, bool),
    Room(bool),
}

impl Lead<'_> {
    fn known(&self) -> bool {
        match self {
            Lead::Person(_, k) | Lead::Room(k) => *k,
        }
    }
}

type Answer = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

/// A fingerprint's first two groups ("3f2a 9c01 …"); the whole one is in the row's sheet.
pub(super) fn short(fp: &str) -> String {
    let g: Vec<&str> = fp.split_whitespace().collect();
    if g.len() > 2 { format!("{} {} …", g[0], g[1]) } else { fp.to_string() }
}

/// A join's words: the whole ask and a neutral line, how it reached you. Contract change: a
/// friend request comes from someone who is not a friend yet, so the row says nothing about
/// whose key asks, and never the key; the row's sheet says both ([`standing`], [`who_sheet`]).
fn join_words(j: &Join) -> (String, String) {
    match &j.chat {
        None => (format!("{} wants to be your friend", j.name), "Used your friend code".into()),
        Some(_) => (format!("{} wants to join {}", j.name, j.where_), "Join request".into()),
    }
}

/// An invitation's words: the whole ask and a neutral line. Whose key sent it is in the row's sheet (839), not on the
/// row.
fn invitation_words(inv: &Invitation) -> (String, String) {
    (format!("{} invites you to {}", inv.by_name, inv.title), "Room invitation".into())
}

/// Whether `key` is a friend's or a teammate's: their Accept is the filled pill; a stranger's is quiet (839).
fn known(key: &str, friends: &[Person], mates: &[Person]) -> bool {
    !standing(key, friends, mates).1
}

/// A friend request from a key that is already a friend's is no request, so the
/// same person never waits in Needs you while listed under Friends: with a node it is answered yes, which adds nothing they did not have, and it leaves the
/// list; the rest wait.
fn settle_known(p: Option<&Peers>, joins: Vec<Join>, friends: &[Person]) -> Vec<Join> {
    let (done, wait): (Vec<Join>, Vec<Join>) = joins.into_iter().partition(|j| j.chat.is_none() && !j.key.is_empty() && friends.iter().any(|f| f.key == j.key));
    if let Some(p) = p {
        for j in &done {
            // One waiting on the host computer is a round trip there: never on a read of the page.
            if j.request.starts_with(ON_HOST) {
                let (p, r) = (p.clone(), j.request.clone());
                std::thread::spawn(move || peers::answer_join(&p, &r, true));
            } else {
                let _ = peers::answer_join(p, &j.request, true);
            }
        }
    }
    wait
}

/// Answer a join. One waiting on the host computer (`host:`) is a round trip there, answered off the window's thread;
/// `done` takes the answer on the window's thread either way.
fn answer_join_then(p: Peers, request: String, yes: bool, cx: &mut App, done: impl FnOnce(Result<(), String>, &mut App) + 'static) {
    if !request.starts_with(ON_HOST) {
        let r = peers::answer_join(&p, &request, yes);
        return done(r, cx);
    }
    let task = cx.background_executor().spawn(async move { peers::answer_join(&p, &request, yes) });
    cx.spawn(async move |cx| {
        let r = task.await;
        cx.update(|cx| {
            done(r, cx);
            cx.refresh_windows();
        });
    })
    .detach();
}

/// An ask's age ("12m") for the right of its row, on the pills' centre line. Contract change: it
/// sat on the detail line's baseline, below the pills it belongs with.
pub(super) fn age_cell(sel: &str, age: String, cx: &App) -> AnyElement {
    let (t, at, said) = (cx.theme(), format!("{sel}-age"), format!("{sel}-age:{age}"));
    div().debug_selector(move || at).flex().items_center().child(label(age, Role::META, t.text3).debug_selector(move || said)).into_any_element()
}

/// One ask in Needs you: the whole ask as the title, one quiet line under it (a stranger's caution leads it in the
/// caution tone, the rest stays quiet), Decline then Accept (quiet too for a stranger). A click on the row outside the
/// pills opens the sheet that says whose `key` (and fingerprint) asks, a join's and an invitation's alike.
#[allow(clippy::too_many_arguments)]
fn ask_row(sel: String, lead: Lead, ask: String, detail: String, (key, fingerprint): (String, String), age: Option<String>, [no, yes]: [Answer; 2], last: bool, cx: &App) -> AnyElement {
    let known = lead.known();
    let mark = match lead {
        Lead::Person(who, _) => nova_kit::marks::person_disc(crate::chat::add::initials(who), crate::people::fill(&key), AVATAR, SharedString::from(format!("{sel}-lead"))),
        // A room invitation reads as one at a glance: the room's small icon, as the sidebar
        // draws a room, on a tile the disc's size.
        Lead::Room(_) => {
            let at = format!("{sel}-room");
            div().debug_selector(move || at).flex_none().size(u(AVATAR)).rounded_full().bg(cx.theme().fill).flex().items_center().justify_center().child(nova_kit::icons::icon("hashtag", 16., cx.theme().text2))
        }
    };
    let r = row(gpui::ElementId::Name(format!("{sel}-row").into()), ask.clone()).flush().height(NEEDS_H).lead(mark, 16., ASK_TEXT_X).role(Role::BODY).last(last);
    let mut r = r.sub(detail.clone());
    let stacked = super::card_w(super::Sub::People) < STACK_BELOW;
    let mut under: Vec<AnyElement> = Vec::new();
    match age {
        Some(age) if stacked => {
            let (at, said) = (format!("{sel}-age"), format!("{sel}-age:{age}"));
            under.push(div().debug_selector(move || at).child(label(age, Role::META, cx.theme().text3).debug_selector(move || said)).into_any_element());
        }
        Some(age) => r = r.right(age_cell(&sel, age, cx)),
        None => {}
    }
    under.push(div().flex_1().into_any_element());
    for ((end, text, main), f) in ANSWERS.into_iter().zip([no, yes.clone()]) {
        let (id, main) = (format!("{sel}-{end}"), main && known);
        let style = format!("{id}:{}", if main { "filled" } else { "quiet" });
        let pill = Button::decision(gpui::ElementId::Name(id.clone().into()), text, main).in_list().on_click(move |_, w, cx| {
            cx.stop_propagation();
            f(w, cx)
        });
        let pill = div().debug_selector(move || id.clone()).child(div().debug_selector(move || style.clone()).child(pill));
        if stacked {
            under.push(pill.into_any_element());
        } else {
            r = r.right(pill);
        }
    }
    let r = r.on_click(move |_, w, cx| {
        let yes = yes.clone();
        who_sheet("people-ask", ask.clone(), &key, &fingerprint, "Accept", move |w, cx| yes(w, cx), w, cx)
    });
    if !stacked {
        return div().debug_selector(move || sel.clone()).child(r).into_any_element();
    }
    // Stacked: the two lines keep the row's width, the age and the pills sit on a strip under them, the rule under both.
    let rule = (!last).then(|| div().mx(u(super::ui::RULE_INSET)).h(u(1.)).bg(cx.theme().hairline));
    let strip = div().h(u(40.)).pb(u(sp_6)).pl(u(ASK_TEXT_X)).pr(u(super::ui::ROW_PAD)).flex().items_center().gap(u(sp_5)).children(under);
    div().debug_selector(move || sel.clone()).child(r.last(true)).child(strip).children(rule).into_any_element()
}

/// Add friend, the one way to add someone. Type their "@login" (friends by GitHub name) or their
/// code, and Find previews either first (805). Or share a code of yours, which says what it does and how long it lasts
/// ([`SHARE_WORDS`]), with Auto-accept beside it because it applies to the code. "Create a code" is no longer a door of
/// its own.
fn join_sheet(p: Option<Peers>, window: &mut Window, cx: &mut App) {
    const ID: &str = "people-join-sheet";
    let field = cx.new(|cx| TextField::new("@GitHub name or a code", Role::BODY, cx));
    let find = {
        let p = p.clone();
        std::rc::Rc::new(move |text: &str, w: &mut Window, cx: &mut App| {
            let code = text.trim().to_string();
            if code.is_empty() {
                return;
            }
            let github = code.starts_with('@');
            let done: Result<(), String> = match &p {
                Some(p) if github => {
                    find_github(p.clone(), code, w, cx);
                    Ok(())
                },
                Some(p) => {
                    join(p.clone(), code, false, w, cx);
                    Ok(())
                },
                None if github && nova_data::api(cx).is_none() => {
                    sample_github(&code, w, cx);
                    Ok(())
                },
                None => Err("Peer chats did not start.".into()),
            };
            match done {
                // The preview's own sheet takes the place of this one.
                Ok(()) => {
                    if overlays::is_open(ID, cx) {
                        overlays::close(w, cx);
                    }
                }
                Err(e) => overlays::toast(Toast::error(e), cx),
            }
            w.refresh();
        })
    };
    {
        let find = find.clone();
        field.update(cx, |f, _| f.on_submit(move |text, w, cx| find(text, w, cx)));
    }
    let f = field.clone();
    let o = overlays::Overlay::sheet(ID, 160., dialog::WIDTH, move |_, cx| {
        let (field, run) = (f.clone(), find.clone());
        let cancel = nova_kit::controls::card::quiet(format!("{ID}-cancel"), "Cancel").on_click(|_, w, cx| overlays::close(w, cx));
        let ok = Button::primary(format!("{ID}-ok"), "Find").size(PillSize::Medium).on_click(move |_, w, cx| {
            let text = field.read(cx).text().to_string();
            run(&text, w, cx)
        });
        let foot = dialog::foot(&format!("{ID}-foot"), [(format!("{ID}-cancel"), cancel)], Some((format!("{ID}-ok"), ok)));
        let body = dialog::body().child(dialog::field(&f, cx)).child(share(cx));
        dialog::shell(ID, ADD_FRIEND, None, body, foot, cx).into_any_element()
    });
    overlays::open(o, window, cx);
    window.focus(&field.focus_handle(cx), cx);
    state(cx).field = Some(field);
}

/// Add friend's other way in: share a code. The words say what it does and how long it lasts, Create makes it,
/// Auto-accept applies to it, and once made it shows with Copy and when it ends.
fn share(cx: &mut App) -> Div {
    let (auto_accept, code) = {
        let s = state(cx);
        (s.auto_accept, s.code.clone())
    };
    let t = cx.theme().clone();
    // Only this page shows the choice: the toggle's own notify draws it again.
    let auto = Toggle::new("people-auto", auto_accept).on_change(|on, _, cx| {
        state(cx).auto_accept = on;
    });
    let create = Button::setting("people-create-code", if code.is_some() { "New code" } else { "Create a code" }, nova_kit::controls::ButtonKind::Secondary).on_click(move |_, _, cx| {
        match (nova_data::api(cx), node(cx)) {
            (Some(api), Some(p)) => make_code(api, p, cx),
            _ => fail("Peer chats did not start.", cx),
        }
        super::state::redraw(cx);
    });
    let said = format!("people-share-words:{SHARE_WORDS}");
    let words = label(SHARE_WORDS, Role::META, t.text2).whitespace_normal().debug_selector(move || said);
    let head = div()
        .debug_selector(|| "people-share-line".into())
        .pt(u(sp_6))
        .flex()
        .items_center()
        .gap(u(sp_5))
        .child(div().flex_1().min_w_0().flex().flex_col().gap(u(nova_kit::units::sp_1)).child(label("Or share a code", Role::BODY, t.text1)).child(words))
        .child(div().flex_none().debug_selector(|| "people-create-code".into()).child(create));
    // On the share words' edge, as one block with them (a settings row would inset it).
    let auto_line = div()
        .debug_selector(|| "people-auto-line".into())
        .flex()
        .items_center()
        .gap(u(sp_5))
        .child(div().flex_1().min_w_0().child(label("Let them in without asking", Role::BODY, t.text1).debug_selector(|| "people-auto-line-title".into())))
        .child(div().flex_none().child(auto));
    let mut col = div().flex().flex_col().gap(u(sp_5)).child(head).child(auto_line);
    if let Some(c) = code {
        let link = c.link.clone();
        let copy = Button::setting("people-copy", "Copy", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, _, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(link.clone()));
            overlays::toast(Toast::done("Copied"), cx);
        });
        let until = nova_data::local_time(c.expires_at).map(|(.., h, m)| crate::pages::home::platform::clock(h, m)).unwrap_or_default();
        // The handle carries the code too, so a scripted run can read it (`note`).
        let drawn = format!("people-code-value:{}", c.code);
        col = col.child(div().debug_selector(move || drawn).child(
            row("people-code", c.code).flush()
                .role(Role::BODY)
                .sub(format!("Works once, until {until} tomorrow"))
                .right(div().debug_selector(|| "people-code-link".into()).child(mono(c.link, 12., t.text2)))
                .right(copy)
                .last(true),
        ));
    }
    col
}

/// What waits for the person's yes, as the sidebar's inbox lists it: each
/// join and invitation in the words its Needs you row says. A join is "join:<request>", an invitation "inv:<chat>".
pub fn requests_of(joins: &[Join], invitations: &[Invitation], friends: &[Person], _mates: &[Person]) -> Vec<nova_shell::sidebar::Request> {
    let initials = |n: &str| SharedString::from(crate::chat::add::initials(n));
    let joins = joins.iter().filter(|j| !(j.chat.is_none() && !j.key.is_empty() && friends.iter().any(|f| f.key == j.key))).map(|j| {
        let (text, line) = join_words(j);
        nova_shell::sidebar::Request { id: format!("join:{}", j.request).into(), initials: initials(&j.name), fill: crate::people::fill(&j.key), text: text.into(), line: line.into(), room: false, glyph: None }
    });
    let invitations = invitations.iter().map(|inv| {
        let (text, line) = invitation_words(inv);
        nova_shell::sidebar::Request { id: format!("inv:{}", inv.chat_id).into(), initials: initials(&inv.by_name), fill: crate::people::fill(&inv.by_key), text: text.into(), line: line.into(), room: true, glyph: None }
    });
    joins.chain(invitations).collect()
}

/// The workspace invites waiting for an answer, as the inbox lists them ("ws:<invite>"), in their Needs you row's
/// words.
pub fn ws_requests(asks: &[WsAsk]) -> Vec<nova_shell::sidebar::Request> {
    let pending = asks.iter().filter(|a| a.state == "pending");
    pending
        .map(|a| nova_shell::sidebar::Request { id: format!("ws:{}", a.id).into(), initials: crate::chat::add::initials(&a.friend).into(), fill: crate::people::fill(&a.from), text: ws_sentence("pending", &a.friend, &a.workspace, &a.role).into(), line: WS_SHARED_NOTICE.into(), room: false, glyph: None })
        .collect()
}

/// What a computer's ask says over its pairing number in the inbox; the number has the next line to itself.
pub(super) const CHECK_NUMBER: &str = "Check that the other screen shows";

/// The computers that wait for this person's yes, as the inbox lists them: one that asked to link here
/// ("dev:<request>") and one that said yes to this computer's ask and waits for this one's ("held:<request>"). Each
/// leads with a computer's icon and says the whole number the other screen shows, to compare before the yes.
pub fn device_requests(waiting: &[DeviceJoin], held: &[DeviceJoin]) -> Vec<nova_shell::sidebar::Request> {
    let ask = |tag: &str, d: &DeviceJoin, held: bool| {
        let (text, _) = super::where_::ask_words(&d.name, &d.pair_number, held);
        // Any kind but the default (a computer) is a served client: a server.
        let glyph = crate::computers::device_form(&d.name, d.kind != Default::default());
        nova_shell::sidebar::Request { id: format!("{tag}:{}", d.request).into(), initials: SharedString::default(), fill: 0, text: text.into(), line: format!("{CHECK_NUMBER}\n{}", d.pair_number).into(), room: false, glyph: Some(glyph) }
    };
    held.iter().map(|d| ask("held", d, true)).chain(waiting.iter().map(|d| ask("dev", d, false))).collect()
}

/// Lists what waits for the sidebar's inbox: the node's asks, or the scenes' staged ones while no node runs.
pub fn publish_requests(cx: &mut App) {
    let list = match node(cx) {
        Some(p) => {
            let people = peers::people(&p);
            let joins = settle_known(Some(&p), peers::joins(&p), &people.friends);
            // Computers first: a device code lasts minutes, a friend's ask a day.
            let mut list = nova_data::api(cx).and_then(|api| api.devices_list().ok()).map(|l| device_requests(&l.waiting, &l.confirm)).unwrap_or_default();
            list.extend(requests_of(&joins, &peers::invitations(&p), &people.friends, &people.teammates));
            list.extend(ws_requests(&ws_asks(cx)));
            list
        }
        None => {
            let s = state(cx);
            let mut list = requests_of(&s.joins, &s.invitations, &s.people.friends, &s.people.teammates);
            list.extend(ws_requests(&s.ws));
            list
        }
    };
    nova_shell::sidebar::set_requests(list, cx);
}

/// An answer from the inbox: a join is let in or not; an accepted invitation opens its chat.
pub fn answer_request(id: &str, yes: bool, window: &mut Window, cx: &mut App) {
    let Some(p) = node(cx) else {
        // The scenes' staged asks: the answer takes the ask away.
        let s = state(cx);
        s.joins.retain(|j| format!("join:{}", j.request) != id);
        s.invitations.retain(|i| format!("inv:{}", i.chat_id) != id);
        if let Some(("ws", invite)) = id.split_once(':') {
            return ws_answer(invite, Some(yes), cx);
        }
        return publish_requests(cx);
    };
    let done = match id.split_once(':') {
        // A computer's ask is answered as its row on Devices answers it; a refusal there is its own toast.
        Some((tag @ ("dev" | "held"), r)) => {
            if let Some(api) = nova_data::api(cx) {
                let what = if tag == "dev" { super::where_::Action::Answer(r.into(), yes) } else { super::where_::Action::Confirm(r.into(), yes) };
                super::where_::act(&api, what, cx);
            }
            Ok(())
        }
        Some(("join", r)) => {
            return answer_join_then(p, r.into(), yes, cx, |done, cx| {
                if let Err(e) = done {
                    fail(e, cx);
                }
                forget(cx);
                publish_requests(cx);
            })
        }
        Some(("ws", invite)) => return ws_answer(invite, Some(yes), cx),
        Some(("inv", chat)) => peers::answer_invitation(&p, chat, yes).map(|_| {
            if yes {
                navigate(Route::Channel(crate::chat::peer::key_of(chat).into()), window, cx);
            }
        }),
        _ => return,
    };
    if let Err(e) = done {
        fail(e, cx);
    }
    forget(cx);
    publish_requests(cx);
}

/// Add friend from anywhere (the sidebar's People, a Personal invite): its sheet over the page that is open.
/// Its first press on a computer that has not accepted the peer-chats notice accepts it, and nothing more is asked. The
/// scenes' sample (no data) only marks it accepted.
pub fn add_friend(window: &mut Window, cx: &mut App) {
    let p = match node(cx) {
        Some(p) if peers::consented(&p) => Some(p),
        _ if nova_data::api(cx).is_none() => {
            state(cx).consent = true;
            None
        }
        _ => match nova_data::accept_peers(cx) {
            Ok(p) => {
                forget(cx);
                Some(p)
            }
            Err(e) => return fail(e, cx),
        },
    };
    join_sheet(p, window, cx);
}

/// The Friends header's way in, and its sheet's title.
pub const ADD_FRIEND: &str = "Add friend";

/// Add friend's other way in, in words: what a code of yours does and how long it lasts (seq-peer's friend code is
/// one use for `DEFAULT_TTL_MS`, 24 hours).
pub const SHARE_WORDS: &str = "Send them a code. They type it in Add friend to add you. It works once, for 24 hours.";

/// "@login": their public card from GitHub, its preview in the sheet that says whose key it is; "@login has not
/// turned this on" when there is none. Nothing is sent before the sheet's yes.
fn find_github(p: Peers, typed: String, window: &mut Window, cx: &mut App) {
    let handle = window.window_handle();
    let job = nova_data::seq_shell::rt::spawn({
        let p = p.clone();
        async move { peers::preview_github(p, typed).await }
    });
    cx.spawn(async move |cx| {
        let r = job.await;
        cx.update(|cx| match r {
            Ok(Ok(seen)) => {
                let _ = handle.update(cx, |_, w, cx| sheet(seen, move |seen, cx| answer(p.clone(), seen, false, cx), w, cx));
            }
            Ok(Err(e)) => fail(e, cx),
            Err(e) => fail(e.to_string(), cx),
        });
    })
    .detach();
}

/// The scenes' GitHub name: "@ana-kim" has a card, any other has not turned it on.
pub const SAMPLE_LOGIN: &str = "ana-kim";

/// The scenes' Add friend by GitHub name (i-people-github, i-people-github-missing): the card's sheet, or the line.
pub fn sample_github(typed: &str, window: &mut Window, cx: &mut App) {
    let login = typed.trim().trim_start_matches('@');
    if login != SAMPLE_LOGIN {
        return fail(nova_data::seq_shell::peers::github_friend::not_on(login), cx);
    }
    let seen = Preview { code: String::new(), maker: format!("Ana Kim (@{SAMPLE_LOGIN})"), key: String::new(), fingerprint: "3f2a 9c01 77de 0b4e 51aa c2f0".into(), leads: Leads::Friend, expires_at: 0 };
    sheet(seen, |_, _| {}, window, cx);
}

/// A 60-character name, for the sample's long row and its test.
pub const LONG_NAME: &str = "Valentina Alexandrina Featherstonehaugh-Worthington Okonkwos";

/// The scenes' People with asks waiting (`people/asks`, no node): two friend joins and an invitation.
fn stage_asks(cx: &mut App) {
    let s = state(cx);
    (s.read, s.consent) = (true, true);
    let now = nova_data::now_ms();
    // No one asks who is already a friend, and one name is long (60 characters) so the shot
    // shows it ending inside its row. Jordan's key is a real one (the curve's base point) and no friend's, so the
    // invitation's sheet shows its fingerprint.
    let join = |name: &str, fingerprint: &str, mins: i64| Join { request: name.into(), key: name.into(), name: name.into(), fingerprint: fingerprint.into(), chat: None, where_: "Friend code".into(), at: Some(now - mins * 60_000) };
    let friend = |key: &str, name: &str| Person { key: key.into(), name: name.into(), online: false, status: String::new(), fingerprint: String::new() };
    s.people.friends = vec![friend("Ana Kim", "Ana Kim"), friend("Sam Ortiz", "Sam Ortiz")];
    s.joins = vec![join("Mia Chen", "3f2a 9c01 77de 0b4e 51aa c2f0", 2), join(LONG_NAME, "7f3a 91c2 0d5e 66b1 a0f4 18c3", 60)];
    s.invitations = vec![Invitation { chat_id: "c1".into(), title: "focus room".into(), by_name: "Jordan Lee".into(), by_key: format!("58{}", "66".repeat(31)), expires_at: 0, at: Some(now - 5 * 60_000) }];
}

/// The scenes' People with workspace invites waiting (`people/ws`, no node): one for an answer with a long name, one
/// joining and one withdrawn.
fn stage_ws(cx: &mut App) {
    let s = state(cx);
    (s.read, s.consent) = (true, true);
    let ask = |id: &str, friend: &str, workspace: &str, role: &str, state: &str| WsAsk { id: id.into(), from: friend.into(), friend: friend.into(), workspace: workspace.into(), role: role.into(), state: state.into() };
    s.people.friends = vec![Person { key: "Ana Ruiz".into(), name: "Ana Ruiz".into(), online: true, status: String::new(), fingerprint: String::new() }];
    (s.joins, s.invitations) = (Vec::new(), Vec::new());
    s.ws = vec![ask("w1", LONG_NAME, "Studio launch plans for the spring catalogue", "admin", "pending"), ask("w2", "Ana Ruiz", "Garden", "member", "joining"), ask("w3", "Bo Chen", "Night shift", "member", "withdrawn")];
}

/// People: invite by code, join by code, what waits for you, friends, teammates and the chats themselves.
pub fn page(arg: &str, window: &mut Window, cx: &mut App) -> Div {
    super::state::watch(window);
    if arg == "asks" && node(cx).is_none() {
        stage_asks(cx);
    }
    if arg == "ws" && node(cx).is_none() {
        stage_ws(cx);
    }
    read(cx);
    let (consent, joins, invitations, friends, mates, chats) = {
        let s = state(cx);
        (s.consent, s.joins.clone(), s.invitations.clone(), s.people.friends.clone(), s.people.teammates.clone(), s.chats.clone())
    };
    let p = node(cx);
    // A chat that is only you and a friend is theirs: their row's Message opens it, so it is not a shared chat here.
    let chats: Vec<Chat> = match &p {
        Some(p) => chats.into_iter().filter(|c| !peers::dm_partner(p, c).iter().any(|k| friends.iter().any(|f| &f.key == k))).collect(),
        None => chats,
    };
    let mut page = div().flex().flex_col().gap(u(sp_8));

    // What waits for a yes leads the page, and only while something waits (grok-ref section 5).
    let joins = settle_known(None, joins, &friends);
    let ws = state(cx).ws.clone();
    let n = joins.len() + invitations.len() + ws.len();
    if n > 0 {
        let now = nova_data::now_ms();
        let age = |at: Option<i64>| at.map(|at| peers::age(at, now));
        let mut waiting = open_section("Needs you", None, cx).debug_selector(|| "people-needs".into());
        let mut k = 0;
        for (i, j) in joins.iter().enumerate() {
            k += 1;
            let answer = |yes: bool| -> Answer {
                let r = j.request.clone();
                std::rc::Rc::new(move |w: &mut Window, cx: &mut App| {
                    if let Some(p) = node(cx) {
                        answer_join_then(p, r.clone(), yes, cx, |done, cx| match done {
                            Ok(()) => forget(cx),
                            Err(e) => fail(e, cx),
                        });
                    }
                    w.refresh();
                })
            };
            let (ask, detail) = join_words(j);
            let lead = Lead::Person(&j.name, known(&j.key, &friends, &mates));
            waiting = waiting.child(ask_row(format!("join-{i}"), lead, ask, detail, (j.key.clone(), j.fingerprint.clone()), age(j.at), [answer(false), answer(true)], k == n, cx));
        }
        for (i, inv) in invitations.iter().enumerate() {
            k += 1;
            let (c1, c2) = (inv.chat_id.clone(), inv.chat_id.clone());
            let yes: Answer = std::rc::Rc::new(move |w: &mut Window, cx: &mut App| match node(cx).map(|p| peers::answer_invitation(&p, &c1, true)) {
                Some(Ok(_)) => navigate(Route::Channel(crate::chat::peer::key_of(&c1).into()), w, cx),
                Some(Err(e)) => fail(e, cx),
                None => w.refresh(),
            });
            let no: Answer = std::rc::Rc::new(move |w: &mut Window, cx: &mut App| match node(cx).map(|p| peers::answer_invitation(&p, &c2, false)) {
                Some(Ok(_)) => forget(cx),
                Some(Err(e)) => fail(e, cx),
                None => w.refresh(),
            });
            let (ask, detail) = invitation_words(inv);
            let lead = Lead::Room(known(&inv.by_key, &friends, &mates));
            waiting = waiting.child(ask_row(format!("inv-{i}"), lead, ask, detail, (inv.by_key.clone(), peers::fingerprint(&inv.by_key)), age(inv.at), [no, yes], k == n, cx));
        }
        for (i, a) in ws.iter().enumerate() {
            waiting = waiting.child(ws_ask_el(i, a, cx));
        }
        page = page.child(waiting);
    }

    // Codes live in the Friends header: each opens its sheet (the Invite card is gone, grok-ref section 5).
    let codes = div()
        .debug_selector(|| "people-codes".into())
        .flex()
        .items_center()
        .gap(u(sp_4))
        .child(div().debug_selector(|| "people-join".into()).child(Button::setting("people-join", ADD_FRIEND, nova_kit::controls::ButtonKind::Secondary).on_click(|_, w, cx| add_friend(w, cx))));
    let mut friends_sec = open_section("Friends", Some(codes.into_any_element()), cx).debug_selector(|| "people-friends".into());
    if !consent {
        friends_sec = friends_sec.child(notice(cx));
    }
    for (i, f) in friends.iter().enumerate() {
        let key = f.key.clone();
        // Message is the row's pill; Remove stays quiet beside it, so a list of friends is not two walls of pills.
        let remove = Button::quiet_text(gpui::ElementId::Name(format!("friend-remove-{i}").into()), "Remove").on_click(move |_, w, cx| {
            cx.stop_propagation();
            match node(cx).map(|p| peers::unfriend(&p, &key)) {
                Some(Ok(_)) => forget(cx),
                Some(Err(e)) => fail(e, cx),
                None => {}
            }
            w.refresh();
        });
        let right = div().flex().items_center().gap(u(sp_6)).child(div().debug_selector(move || format!("friend-remove-{i}")).child(remove)).child(message_button(format!("friend-message-{i}"), f));
        friends_sec = friends_sec.child(person_row(format!("friend-{i}"), f, Some(right.into_any_element()), cx));
    }
    for (i, f) in mates.iter().enumerate() {
        friends_sec = friends_sec.child(person_row(format!("mate-{i}"), f, Some(message_button(format!("mate-message-{i}"), f).into_any_element()), cx));
    }
    page = page.child(friends_sec).child(advanced(cx));

    // No friends or shared chats: Friends keeps its two codes, and Shared chats, with nothing to add, is not drawn (no
    // empty-state filler).
    if chats.is_empty() {
        return page;
    }
    let mut chats_sec = open_section("Shared chats", None, cx);
    let devices: Vec<(String, String)> = match chats.iter().any(|c| !c.moved_to.is_empty()) {
        true => nova_data::api(cx).and_then(|a| a.devices_list().ok()).map(|l| l.devices.into_iter().map(|d| (d.key, d.name)).collect()).unwrap_or_default(),
        false => vec![],
    };
    for (i, c) in chats.iter().enumerate() {
        chats_sec = chats_sec.child(chat_row(i, c, &devices, cx));
    }
    page.child(chats_sec)
}

#[cfg(test)]
mod tests {
    //! The whole People slice between machines in one process, with no internet: the app's node runs on the
    //! in-memory network with an in-memory key (`nova_data::testing::mem_peers`), the friend is a plain `Machine`
    //! beside it, and every frame travels on `MemNetwork` — never the OS credential store, never a socket.

    use super::*;
    use crate::Nova;
    use gpui::TestAppContext;
    use nova_data::seq_shell::peers::commands::now_ms;
    use nova_data::seq_shell::peers::machine::{Machine, NetFactory};
    use nova_data::seq_shell::peers::net::{MemNetwork, Net};
    use nova_data::seq_shell::peers::testing::MemVault;
    use nova_data::seq_shell::rt;
    use nova_data::sequence_core::approval::Mode;
    use nova_shell::Chrome;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    /// A chat that moved from here to another of this person's computers names where it runs, not this computer's link.
    #[test]
    fn a_moved_chat_row_says_where_it_runs() {
        let chat = |role: &str, moved_to: &str| Chat { chat_id: "c1".into(), title: "Launch".into(), role: role.into(), link: "online".into(), moved_to: moved_to.into() };
        let devices = [("aa11".to_string(), "Studio PC".to_string())];
        assert_eq!(chat_sub(&chat("host", "aa11"), &devices), "Runs on Studio PC");
        assert_eq!(chat_sub(&chat("host", "ff99"), &devices), "Runs on another computer", "a computer not listed here");
        assert_eq!(chat_sub(&chat("host", ""), &devices), "Hosted here, online");
        assert_eq!(chat_sub(&chat("member", ""), &devices), "online");
    }

    const T0: i64 = 1_792_600_000_000;

    /// A second computer on the same in-memory network: its own folder, its own key, already past the notice.
    struct Other {
        m: Machine,
        _vault: Arc<MemVault>,
        _dir: PathBuf,
    }

    fn other(net: &MemNetwork, root: &Path, name: &str) -> Other {
        let dir = root.join(format!("{name}-{}", now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let vault = Arc::new(MemVault::default());
        let net = net.clone();
        let f: NetFactory = Box::new(move |id, _| Ok(Box::new(net.join(id.key())) as Box<dyn Net>));
        let mut m = Machine::open(&dir, &*vault, name, f, T0).expect("open");
        m.acknowledge(T0).expect("consent");
        Other { m, _vault: vault, _dir: dir }
    }

    /// A booted app whose peer node runs on `net` (an in-memory key, counted starts, no OS vault, no internet).
    fn boot(cx: &mut TestAppContext, tag: &str, net: &MemNetwork) {
        cx.executor().allow_parking();
        let start = nova_data::testing::mem_peers(net, Arc::new(MemVault::default()), Arc::new(AtomicUsize::new(0)));
        let booted = nova_data::testing::boot_temp_with(tag, start);
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
    }

    /// Pump `other`'s machine until `done` says so, on a clock 50x real time so a 30 s redeem retry lands in ~600 ms
    /// (our node pumps itself on its thread; its answer frames still arrive here on `pump`). At most 10 s real.
    fn until(m: &mut Machine, what: &str, mut done: impl FnMut(&mut Machine) -> bool) {
        let mut now = now_ms();
        for _ in 0..1000 {
            if done(m) {
                return;
            }
            now += 500;
            let _ = m.pump(now);
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("never happened: {what}");
    }

    /// Pump our node on a clock 50x real time (its pending re-asks wait on machine time, not the thread's now).
    fn pump_ours(p: &Peers, now: i64) {
        let _ = p.with(|m| m.pump(now));
    }

    /// Pump `other` on a thread while the test's main thread awaits an async command; the machine comes back.
    fn pump_loop(mut m: Machine) -> (Arc<AtomicBool>, std::thread::JoinHandle<Machine>) {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let handle = std::thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                let _ = m.pump(now_ms());
                std::thread::sleep(Duration::from_millis(10));
            }
            m
        });
        (stop, handle)
    }

    /// The whole friend flow as the page drives it: our code out, their join in, our one yes, friends both ways.
    fn befriend(p: &Peers, other: &mut Other, cx: &mut TestAppContext) {
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let code = peers::invite_friend(&api, p, false).expect("make the code");
        assert_eq!(code.link, format!("sequence://join/{}", code.code));
        // The redeem waits on our machine answering: pump it (its own thread also runs, but not on this clock).
        let ours = p.clone();
        let joined = other
            .m
            .redeem_blocking(&code.code, true, now_ms(), move || {
                let _ = ours.with(|m| m.pump(now_ms()));
            })
            .expect("redeem");
        assert_eq!(joined["reply"], "pending", "{joined}");
        until(&mut other.m, "their join asks us", |_| !peers::joins(p).is_empty());
        let j = peers::joins(p).remove(0);
        assert_eq!(j.name, "Bo");
        assert_eq!(j.where_, "Friend code");
        peers::answer_join(p, &j.request, true).expect("accept the join");
        until(&mut other.m, "both sides friends", |m| {
            peers::people(p).friends.len() == 1
                && m.list_friends()["friends"].as_array().is_some_and(|f| f.len() == 1)
        });
    }

    /// `other` hosts a chat, invites us, we accept, and `c1` has `text` in its messages.
    fn invite_and_chat(p: &Peers, other: &mut Other, text: &str) {
        let now = now_ms();
        other.m.host_chat("c1", "Editor", None, &[], Mode::Auto, None, now).expect("host");
        let ours: String = p.with(|m| Ok(m.key().to_hex())).unwrap();
        other.m.invite_to_chat("c1", &ours, now).expect("invite a friend");
        until(&mut other.m, "the invitation reaches us", |_| !peers::invitations(p).is_empty());
        let inv = peers::invitations(p).remove(0);
        assert_eq!((inv.chat_id.as_str(), inv.title.as_str()), ("c1", "Editor"));
        peers::answer_invitation(p, "c1", true).expect("accept");
        until(&mut other.m, "we are in the roster", |_| {
            peers::members(p, "c1").iter().any(|(_, n)| n == "Ana")
        });
        peers::send(p, "c1", text, vec![]).expect("send");
        until(&mut other.m, "the message is on both machines", |m| {
            peers::messages(p, "c1", 50).iter().any(|m| m.text == text)
                && m.messages("c1", 50).map(|v| v.iter().any(|m| m["text"] == text)).unwrap_or(false)
        });
    }

    #[gpui::test]
    fn nothing_runs_until_the_notice_is_accepted(cx: &mut TestAppContext) {
        let net = MemNetwork::new();
        boot(cx, "notice", &net);
        cx.update(|cx| {
            assert!(nova_data::peers(cx).is_none(), "no key read, no thread, no socket before the yes");
        });
        let p = cx.update(|cx| nova_data::accept_peers(cx).expect("the node starts on the yes"));
        assert!(peers::consented(&p));
        cx.update(|cx| {
            read(cx);
            let s = state(cx);
            assert!(s.consent);
            assert!(s.people.friends.is_empty() && s.chats.is_empty());
        });
    }

    #[gpui::test]
    fn a_friend_code_redeemed_ends_in_friends(cx: &mut TestAppContext) {
        let net = MemNetwork::new();
        boot(cx, "friend", &net);
        let p = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
        let mut bo = other(&net, &std::env::temp_dir().join("nova-people-bo"), "Bo");
        befriend(&p, &mut bo, cx);
        assert_eq!(peers::people(&p).friends[0].name, "Bo");
    }

    /// A friend's Message starts the chat that is only the two of you (hosted here under their name, them invited) and
    /// opens it; Message again opens that same chat and starts no second one; their yes makes them a member of it.
    #[gpui::test]
    fn message_starts_one_chat_with_a_friend_and_opens_it_again(cx: &mut TestAppContext) {
        let net = MemNetwork::new();
        boot(cx, "message", &net);
        let p = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
        let root = nova_data::testing::TestDir::new(format!("nova-people-message-{}", std::process::id()));
        let mut bo = other(&net, root.path(), "Bo");
        befriend(&p, &mut bo, cx);
        let key = bo.m.key().to_hex();
        let dir = cx.update(|cx| nova_data::data_dir(cx).unwrap());
        assert!(peers::chats(&dir, &p).is_empty());

        let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("people".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
        vcx.run_until_parked();
        let pill = vcx.debug_bounds("friend-message-0").expect("the friend's Message");
        vcx.simulate_click(pill.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        let chat = vcx.update(|_, cx| crate::pages::chat::person_chat(&key, cx)).expect("the chat with Bo exists");
        // It opens on the friend's own row, the chat living with the person, not as a thread.
        assert_eq!(nova.read_with(vcx, |v, _| v.route.clone()), Route::Dm(crate::real::person_key(&key).into()), "and it is open, on Bo's row");
        let chats = peers::chats(&dir, &p);
        assert_eq!(chats.iter().map(|c| (c.title.as_str(), c.role.as_str())).collect::<Vec<_>>(), [("Bo", "host")]);
        assert_eq!(peers::invited(&p, &chat).iter().map(|i| (i.name.clone(), i.key.clone())).collect::<Vec<_>>(), [("Bo".to_string(), key.clone())], "Bo is invited, not in");

        // Again, from anywhere: the same chat, never a second one.
        vcx.update(|w, cx| message(&key, "Bo", w, cx));
        vcx.run_until_parked();
        assert_eq!(peers::chats(&dir, &p).len(), 1);
        assert_eq!(vcx.update(|_, cx| crate::pages::chat::person_chat(&key, cx)).as_deref(), Some(chat.as_str()));

        until(&mut bo.m, "the invitation reaches Bo", |m| !m.invitations_view().as_array().is_none_or(|i| i.is_empty()));
        bo.m.accept_invite(&chat, true, None, now_ms()).expect("Bo says yes");
        until(&mut bo.m, "Bo is in", |_| {
            pump_ours(&p, now_ms());
            peers::member_rows(&p, &chat).iter().any(|m| m.key == key)
        });
        assert!(peers::invited(&p, &chat).is_empty());
        assert_eq!(vcx.update(|_, cx| crate::pages::chat::person_chat(&key, cx)).as_deref(), Some(chat.as_str()), "still the one chat");
    }

    /// Message pressed in the People sheet for the chat already open under it changed no route, so the sheet stayed up
    /// over the chat and the press seemed to do nothing: the sheet goes and the chat shows.
    #[gpui::test]
    fn message_in_the_people_sheet_shows_the_chat_open_under_it(cx: &mut TestAppContext) {
        let net = MemNetwork::new();
        boot(cx, "message-sheet", &net);
        let p = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
        let root = nova_data::testing::TestDir::new(format!("nova-people-message-sheet-{}", std::process::id()));
        let mut bo = other(&net, root.path(), "Bo");
        befriend(&p, &mut bo, cx);
        let key = bo.m.key().to_hex();

        let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::NewThread, Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
        vcx.run_until_parked();
        vcx.update(|w, cx| message(&key, "Bo", w, cx));
        vcx.run_until_parked();
        assert_eq!(nova.read_with(vcx, |v, _| v.route.clone()), Route::Dm(crate::real::person_key(&key).into()), "the chat with Bo is open");
        vcx.update(|w, cx| nova.update(cx, |v, cx| v.go_to(Route::SettingsPage("people".into()), w, cx)));
        vcx.run_until_parked();
        assert_eq!(vcx.update(|_, cx| overlays::open_id(cx)).as_deref(), Some(crate::pages::modal::ID), "People opens as a sheet");
        let pill = vcx.debug_bounds("friend-message-0").expect("the friend's Message");
        vcx.simulate_click(pill.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(nova.read_with(vcx, |v, _| v.route.clone()), Route::Dm(crate::real::person_key(&key).into()), "the chat with Bo opens");
        assert_eq!(vcx.update(|_, cx| overlays::open_id(cx)), None, "and the sheet goes, so the chat shows");
    }

    /// Messaging a friend once listed a thread named after them under Threads, beside their
    /// People row. The chat with a friend lives on that row alone: no Threads row, no Shared chats row; a group chat
    /// still lists as a thread.
    #[gpui::test]
    fn a_friends_chat_lives_on_their_row_not_in_threads(cx: &mut TestAppContext) {
        let net = MemNetwork::new();
        boot(cx, "dm-row", &net);
        let p = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
        let root = nova_data::testing::TestDir::new(format!("nova-people-dmrow-{}", std::process::id()));
        let mut bo = other(&net, root.path(), "Bo");
        befriend(&p, &mut bo, cx);
        let key = bo.m.key().to_hex();
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let chat = peers::start_chat(&api, &p, &key, "Bo").expect("the chat with Bo");
        invite_and_chat(&p, &mut bo, "a group chat");
        let m = crate::real::sidebar(&api);
        let threads: Vec<String> = m.sections.iter().flat_map(|s| &s.channels).map(|c| c.key.to_string()).collect();
        assert!(!threads.contains(&crate::chat::peer::key_of(&chat)), "no thread for the chat with Bo: {threads:?}");
        assert!(threads.contains(&crate::chat::peer::key_of("c1")), "the group chat is still a thread: {threads:?}");
        assert!(m.direct.iter().any(|d| d.key.as_ref() == crate::real::person_key(&key)), "Bo's row is there");
        let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("people".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("peer-chat-0").is_some(), "the group chat is a shared chat");
        assert!(vcx.debug_bounds("peer-chat-1").is_none(), "the chat with Bo is not");
    }

    #[gpui::test]
    fn joining_with_a_friends_code_runs_the_async_path(cx: &mut TestAppContext) {
        let net = MemNetwork::new();
        boot(cx, "join", &net);
        let p = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
        let mut bo = other(&net, &std::env::temp_dir().join("nova-people-bo2"), "Bo");
        let made = bo.m.create_invite("friend", None, false, None, now_ms()).expect("their code");
        let (code, theirs) = (made["code"].as_str().unwrap().to_string(), bo.m.key().to_hex());
        let Other { m, .. } = bo;
        let (stop, handle) = pump_loop(m);
        // The page's Join: the preview, then the join of what it showed (805), each awaited on the seq-shell runtime
        // while both pumps run. A door joins only its own kind of code, before anything travels.
        let seen = rt::block_on(peers::preview(p.clone(), code)).expect("the preview");
        assert_eq!((seen.maker.as_str(), &seen.leads), ("Bo", &Leads::Friend));
        assert_eq!(seen.key, theirs, "839: the preview carries the maker's key");
        let device = Preview { leads: Leads::Device { name: "Bo".into(), pair_number: "0".into() }, ..seen.clone() };
        assert_eq!(rt::block_on(peers::join_with_code(p.clone(), device, false)), Err(peers::A_DEVICE_CODE.to_string()));
        assert_eq!(rt::block_on(peers::join_with_code(p.clone(), seen.clone(), true)), Err(peers::NOT_A_DEVICE_CODE.to_string()));
        let r = rt::block_on(peers::join_with_code(p.clone(), seen, false));
        stop.store(true, Ordering::Relaxed);
        let mut m = handle.join().expect("the pump thread");
        assert_eq!(r.expect("answered")["reply"], "pending");
        let _ = m.pump(now_ms());
        let req = m.pending_joins().remove(0)["request"].as_str().unwrap().to_string();
        m.approve_join(&req, true, now_ms()).expect("their yes");
        let mut now = now_ms();
        for _ in 0..1000 {
            if peers::people(&p).friends.len() == 1 {
                break;
            }
            now += 500;
            pump_ours(&p, now);
            let _ = m.pump(now_ms());
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(peers::people(&p).friends[0].name, "Bo");
    }

    #[gpui::test]
    fn an_invitation_opens_a_peer_chat_and_its_messages(cx: &mut TestAppContext) {
        let net = MemNetwork::new();
        boot(cx, "chat", &net);
        let p = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
        let mut bo = other(&net, &std::env::temp_dir().join("nova-people-bo3"), "Bo");
        befriend(&p, &mut bo, cx);
        invite_and_chat(&p, &mut bo, "hello from us");
        // The sidebar's rows and the thread's route agree.
        let chats = cx.update(|cx| peers::chats(&nova_data::data_dir(cx).unwrap(), &p));
        assert_eq!(chats.len(), 1);
        assert_eq!(chats[0].title, "Editor");
        assert_eq!(crate::chat::peer::key_of(&chats[0].chat_id), "peer:c1");
        assert_eq!(crate::chat::peer::chat_of("peer:c1"), Some("c1"));
    }

    #[gpui::test]
    fn the_people_page_lists_the_friend_and_the_chat(cx: &mut TestAppContext) {
        let net = MemNetwork::new();
        boot(cx, "page", &net);
        let p = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
        let mut bo = other(&net, &std::env::temp_dir().join("nova-people-bo4"), "Bo");
        befriend(&p, &mut bo, cx);
        invite_and_chat(&p, &mut bo, "hi");
        let (_nova, vcx) = cx.add_window_view(|_, _| {
            Nova::new(Route::SettingsPage("people".into()), Chrome::Win)
        });
        assert!(vcx.debug_bounds("friend-0").is_some(), "the friend is a row");
        assert!(vcx.debug_bounds("peer-chat-0").is_some(), "the chat is a row");
        // Contract change: the invite is inside Add friend's sheet, not a header button.
        assert!(vcx.debug_bounds("people-join").is_some(), "Add friend, where a code is shared");
    }

    /// Type `code` in the join field, click Join and draw until `done` (the preview's steps run on the seq-shell runtime
    /// while `other` pumps on its thread). At most 10 s.
    fn type_and_join(vcx: &mut gpui::VisualTestContext, code: &str, done: impl Fn(&mut gpui::VisualTestContext) -> bool) {
        // Add friend (Friends header) opens the sheet; its Find previews the code or the GitHub name's card.
        let b = vcx.debug_bounds("people-join").expect("the Add friend pill");
        vcx.simulate_click(gpui::point(b.left() + gpui::px(4.), b.top() + gpui::px(4.)), gpui::Modifiers::none());
        vcx.run_until_parked();
        let field = vcx.update(|_, cx| state(cx).field.clone().expect("the sheet's code field"));
        vcx.update(|_, cx| field.update(cx, |f, cx| f.set_text(code.to_string(), cx)));
        let b = vcx.debug_bounds("people-join-sheet-ok").expect("the sheet's Join");
        vcx.simulate_click(gpui::point(b.left() + gpui::px(4.), b.top() + gpui::px(4.)), gpui::Modifiers::none());
        for _ in 0..1000 {
            vcx.run_until_parked();
            if done(vcx) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("Join never got there");
    }

    /// Add friend's sheet is the kit's confirm dialog: the title with its close, the person (their avatar, name, and
    /// @login with the short key), and one Add friend at the card pill's size. Adding someone is never a
    /// warning, so no caution line (it read as an error).
    #[gpui::test]
    fn the_add_friend_sheet_shows_the_person_and_no_caution(cx: &mut TestAppContext) {
        let vcx = people_with(cx, &[], false);
        vcx.update(|w, cx| sample_github(&format!("@{SAMPLE_LOGIN}"), w, cx));
        vcx.run_until_parked();
        assert!(vcx.update(|_, cx| overlays::is_open("people-preview", cx)), "the sheet is open");
        for sel in ["people-preview-close", "people-preview-avatar", "people-preview-name", "people-preview-login", "people-preview-key", "people-preview-ok"] {
            assert!(vcx.debug_bounds(sel).is_some(), "{sel}");
        }
        let caution: &'static str = Box::leak(format!("people-preview-caution:{STRANGER}").into_boxed_str());
        assert!(vcx.debug_bounds(caution).is_none(), "no caution line");
        let (face, name, login, key) = (vcx.debug_bounds("people-preview-avatar").unwrap(), vcx.debug_bounds("people-preview-name").unwrap(), vcx.debug_bounds("people-preview-login").unwrap(), vcx.debug_bounds("people-preview-key").unwrap());
        assert!(name.left() > face.right(), "the name beside the face");
        // Contract change: the mono key line under the person made three kinds of text, too many. Two styles: the name,
        // then one secondary line with the @login and the short key; the whole key is the short key's tooltip.
        assert!(key.top() == login.top() && key.size.height == login.size.height && key.left() > login.right(), "the short key shares the login's line and role: {login:?} {key:?}");
        assert!(login.top() >= name.bottom() && key.top() < face.bottom(), "two lines, both beside the face, none under it: {face:?} {key:?}");
        assert_eq!(short_key("3f2a 9c01 77de 0b4e 51aa c2f0"), "Key 3f2a 9c01", "the short key: its first two groups");
        let ok = vcx.debug_bounds("people-preview-ok").unwrap();
        assert_eq!(ok.size.height, gpui::px(nova_kit::controls::card::PILL_H), "the card pill");
        assert!(ok.size.width >= gpui::px(96.), "at least 96 wide: {ok:?}");
        vcx.simulate_click(ok.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert!(!vcx.update(|_, cx| overlays::is_open("people-preview", cx)), "Add friend closes it");
    }

    /// Add friend with "@login" (friends by GitHub name): their public card on a fake GitHub, its code's preview in the
    /// sheet, nothing asked of them before the sheet's yes, then one friend ask that waits for theirs. A name with no
    /// card says one line and opens nothing.
    #[gpui::test]
    fn add_friend_by_github_name_asks_and_waits_for_their_yes(cx: &mut TestAppContext) {
        use nova_data::seq_shell::peers::github_friend::{not_on, Card, FILE};
        use nova_data::seq_shell::peers::github_link::fake::FakeGitHub;
        let net = MemNetwork::new();
        boot(cx, "github-friend", &net);
        let p = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
        let mut bo = other(&net, &std::env::temp_dir().join("nova-people-bo-gh"), "Bo");
        let made = bo.m.create_invite("friend", None, false, None, now_ms()).unwrap();
        let card = Card { key: bo.m.key().to_hex(), name: "Bo".into(), code: made["code"].as_str().unwrap().into(), expires_at: now_ms() + 3_600_000 };
        let gh = FakeGitHub::new(&[]);
        gh.put_public("bo-gh", FILE, &nova_data::serde_json::to_string(&card).unwrap());
        peers::use_github(Some((Arc::new(gh), String::new())));
        let Other { m, .. } = bo;
        let (stop, handle) = pump_loop(m);
        let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("people".into()), Chrome::Win));
        vcx.run_until_parked();

        let toasts = |vcx: &mut gpui::VisualTestContext| vcx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts());
        let missing = not_on("sam-ortiz");
        type_and_join(vcx, "@sam-ortiz", |vcx| toasts(vcx).iter().any(|t| t.as_ref() == missing));
        assert!(!vcx.update(|_, cx| overlays::is_open("people-preview", cx)), "no card: no sheet");
        type_and_join(vcx, "@bo-gh", |vcx| vcx.update(|_, cx| overlays::is_open("people-preview", cx)));
        stop.store(true, Ordering::Relaxed);
        let mut m = handle.join().expect("the pump thread");
        let _ = m.pump(now_ms());
        assert!(m.pending_joins().is_empty(), "nothing asks Bo before the sheet's yes");

        let (stop, handle) = pump_loop(m);
        let b = vcx.debug_bounds("people-preview-ok").expect("the sheet's yes");
        vcx.simulate_click(gpui::point(b.left() + gpui::px(4.), b.top() + gpui::px(4.)), gpui::Modifiers::none());
        for _ in 0..1000 {
            vcx.run_until_parked();
            if toasts(vcx).iter().any(|t| t.as_ref() == "Waiting for their yes.") {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        stop.store(true, Ordering::Relaxed);
        let mut m = handle.join().expect("the pump thread");
        let _ = m.pump(now_ms());
        let asks = m.pending_joins();
        assert_eq!(asks.len(), 1, "the yes asks: {asks:?}");
        assert_eq!((asks[0]["kind"].as_str(), asks[0]["name"].as_str()), (Some("friend"), Some("Ana")), "a friend ask, the card's code");
        assert!(peers::people(&p).friends.is_empty(), "not a friend before Bo's yes");
        peers::use_github(None);
    }

    /// 805: People's Join shows the code's preview first, in the kit's confirm sheet, and nothing joins before the
    /// sheet's yes; the yes joins exactly that. A device code is refused in one line pointing to Settings > Devices,
    /// with no sheet and nothing asked of its maker.
    #[gpui::test]
    fn join_previews_the_code_first_and_refuses_a_device_code(cx: &mut TestAppContext) {
        let net = MemNetwork::new();
        boot(cx, "preview", &net);
        cx.update(|cx| nova_data::accept_peers(cx).unwrap());
        let mut bo = other(&net, &std::env::temp_dir().join("nova-people-bo6"), "Bo");
        let friend = bo.m.create_invite("friend", None, false, None, now_ms()).unwrap()["code"].as_str().unwrap().to_string();
        let device = bo.m.create_invite("invitation", Some(nova_data::serde_json::json!({ "into": "device" })), false, None, now_ms()).unwrap();
        let device = device["code"].as_str().unwrap().to_string();
        let Other { m, .. } = bo;
        let (stop, handle) = pump_loop(m);
        let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("people".into()), Chrome::Win));
        vcx.run_until_parked();

        let toasts = |vcx: &mut gpui::VisualTestContext| vcx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts());
        type_and_join(vcx, &device, |vcx| toasts(vcx).iter().any(|t| t.as_ref() == peers::A_DEVICE_CODE));
        assert!(!vcx.update(|_, cx| overlays::is_open("people-preview", cx)), "a device code opens no preview here");
        type_and_join(vcx, &friend, |vcx| vcx.update(|_, cx| overlays::is_open("people-preview", cx)));
        stop.store(true, Ordering::Relaxed);
        let mut m = handle.join().expect("the pump thread");
        let _ = m.pump(now_ms());
        assert!(m.pending_joins().is_empty(), "nothing asks Bo before the sheet's yes, nor for the device code");

        let (stop, handle) = pump_loop(m);
        let b = vcx.debug_bounds("people-preview-ok").expect("the sheet's Join");
        vcx.simulate_click(gpui::point(b.left() + gpui::px(4.), b.top() + gpui::px(4.)), gpui::Modifiers::none());
        for _ in 0..1000 {
            vcx.run_until_parked();
            if toasts(vcx).iter().any(|t| t.as_ref() == "Waiting for their yes.") {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        stop.store(true, Ordering::Relaxed);
        let mut m = handle.join().expect("the pump thread");
        let _ = m.pump(now_ms());
        let asks = m.pending_joins();
        assert_eq!(asks.len(), 1, "the yes joins: {asks:?}");
        assert_eq!((asks[0]["kind"].as_str(), asks[0]["name"].as_str()), (Some("friend"), Some("Ana")), "the friend code the sheet showed");
    }

    #[gpui::test]
    fn the_peer_thread_lists_the_chats_messages(cx: &mut TestAppContext) {
        let net = MemNetwork::new();
        boot(cx, "thread", &net);
        let p = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
        let mut bo = other(&net, &std::env::temp_dir().join("nova-people-bo5"), "Bo");
        befriend(&p, &mut bo, cx);
        invite_and_chat(&p, &mut bo, "a note Bo should read");
        let (_nova, vcx) = cx.add_window_view(|_, _| {
            Nova::new(Route::Channel("peer:c1".into()), Chrome::Win)
        });
        assert!(vcx.debug_bounds("peer-msg-0").is_some(), "the message is drawn");
        assert!(vcx.debug_bounds("peer-chat-send").is_some(), "the composer is drawn");
        // Bo's reply lands as a peer://message event and the view re-reads.
        bo.m.send("c1", "read it", &[], None, now_ms()).expect("Bo writes");
        for _ in 0..1000 {
            vcx.run_until_parked();
            let _ = bo.m.pump(now_ms());
            if vcx.debug_bounds("peer-msg-1").is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("Bo's message never drew");
    }

    /// A Join pressed again while it goes through stays quiet. A Join the core cannot take (the invite was declined, or
    /// lapsed while its pending row was on screen and the page had not reread it yet) says so in one sentence, never
    /// passes as joined, and the stale row goes.
    #[gpui::test]
    fn a_join_on_a_lapsed_workspace_invite_says_so_and_the_row_goes(cx: &mut TestAppContext) {
        let net = MemNetwork::new();
        boot(cx, "ws-lapsed", &net);
        let p = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
        let root = nova_data::testing::TestDir::new(format!("nova-people-ws-lapsed-{}", std::process::id()));
        let mut bo = other(&net, root.path(), "Bo");
        befriend(&p, &mut bo, cx);
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let ours: String = p.with(|m| Ok(m.key().to_hex())).unwrap();
        for name in ["Twice", "Declined", "Lapsed"] {
            let team = bo.m.ws_share(name, now_ms()).expect("Bo shares a workspace");
            let role = nova_data::serde_json::from_value(nova_data::serde_json::json!("member")).unwrap();
            bo.m.ws_invite(&team, &ours, role, now_ms()).expect("Bo invites us");
        }
        let received = || api.ws_invites().ok().and_then(|v| v["received"].as_array().cloned()).unwrap_or_default();
        until(&mut bo.m, "the invites reach us", |_| received().len() == 3);
        let id = |name: &str| received().iter().find(|i| i["name"] == name).and_then(|i| i["id"].as_str().map(String::from)).unwrap();
        let (twice, declined, lapsed) = (id("Twice"), id("Declined"), id("Lapsed"));
        let until_ms = received().iter().map(|i| i["expires_at"].as_i64().unwrap()).max().unwrap();
        let toasts = |cx: &mut TestAppContext| cx.update(|cx| nova_kit::overlays::layer(cx).read(cx).toast_texts());

        cx.update(|cx| ws_answer(&twice, Some(true), cx));
        cx.update(|cx| ws_answer(&twice, Some(true), cx));
        assert!(toasts(cx).is_empty(), "a second press on a Join going through says nothing: {:?}", toasts(cx));
        assert_eq!(cx.update(|cx| ws_reply(&api, &twice, true, cx)), Ok(()));

        assert_eq!(cx.update(|cx| ws_reply(&api, &declined, false, cx)), Ok(()));
        assert_eq!(cx.update(|cx| ws_reply(&api, &declined, true, cx)), Err(WS_GONE.to_string()), "a declined invite is never joined quietly");

        // The pending invite lapses on our clock; its row, as the page last read it, is still there to press.
        cx.update(|cx| {
            state(cx).read = false;
            read(cx);
        });
        let row = cx.update(|cx| state(cx).ws.iter().find(|a| a.id == lapsed).map(|a| a.state.clone()));
        assert_eq!(row.as_deref(), Some("pending"), "control: the pending row is on the page");
        pump_ours(&p, until_ms + 1);
        cx.update(|cx| state(cx).read = true);
        cx.update(|cx| ws_answer(&lapsed, Some(true), cx));
        let said = toasts(cx);
        assert!(said.iter().any(|t| t.as_ref() == WS_GONE), "one plain sentence says why: {said:?}");
        cx.update(read);
        assert!(cx.update(|cx| state(cx).ws.iter().all(|a| a.id != lapsed)), "the stale row goes");
    }

    /// Decline, and Dismiss on a withdrawn row, on an invite the core no longer holds say the same plain sentence,
    /// never the core's words.
    #[gpui::test]
    fn a_decline_or_dismiss_on_a_gone_workspace_invite_says_so(cx: &mut TestAppContext) {
        let net = MemNetwork::new();
        boot(cx, "ws-gone", &net);
        cx.update(|cx| nova_data::accept_peers(cx).unwrap());
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        assert_eq!(cx.update(|cx| ws_reply(&api, "w1", false, cx)), Err(WS_GONE.to_string()));
        cx.update(|cx| ws_answer("w1", None, cx));
        let said = cx.update(|cx| nova_kit::overlays::layer(cx).read(cx).toast_texts());
        assert_eq!(said.iter().map(|t| t.to_string()).collect::<Vec<_>>(), [WS_GONE], "Dismiss says it too");
    }

    /// Workspace invites a friend sent wait in Needs you. One for an answer says the whole ask with the
    /// shared-workspace notice under it, before the yes, then Decline and Accept; joining waits for the host's computer
    /// with nothing to press; withdrawn says so with Dismiss. The inbox lists only the one for an answer. At 720 px the
    /// long ask wraps inside the card with its pills under it; Accept turns it to joining and Dismiss takes the
    /// withdrawn one away.
    #[gpui::test]
    fn a_friends_workspace_invites_wait_in_needs_you_each_in_its_sentence(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.update(stage_ws);
        let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("people".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
        vcx.run_until_parked();
        let words = vcx.update(|w, cx| {
            w.refresh();
            let ((), words) = nova_kit::typeface::words_in(|| w.draw(cx).clear(cx));
            words.into_iter().map(|s| s.to_string()).collect::<Vec<_>>()
        });
        let ask = ws_sentence("pending", LONG_NAME, "Studio launch plans for the spring catalogue", "admin");
        for line in [ask, WS_SHARED_NOTICE.into(), ws_sentence("joining", "Ana Ruiz", "", ""), ws_sentence("withdrawn_here", "Bo Chen", "", "")] {
            assert!(words.contains(&line), "{line:?} in {words:?}");
        }
        assert!(vcx.debug_bounds("ws-0-no").is_some() && vcx.debug_bounds("ws-0-yes").is_some(), "Decline and Accept");
        assert!(vcx.debug_bounds("ws-1-yes").is_none() && vcx.debug_bounds("ws-1-no").is_none(), "nothing to press while joining");
        assert!(vcx.debug_bounds("ws-2-dismiss").is_some() && vcx.debug_bounds("ws-2-yes").is_none(), "a withdrawn one is dismissed");
        vcx.update(|_, cx| publish_requests(cx));
        let inbox = vcx.update(|_, cx| cx.try_global::<nova_shell::sidebar::Requests>().map(|r| r.0.iter().map(|q| q.id.to_string()).collect::<Vec<_>>()));
        assert_eq!(inbox, Some(vec!["ws:w1".to_string()]));

        vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_MIN_W), gpui::px(1400.)));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let needs = vcx.debug_bounds("people-needs").expect("Needs you drawn");
        let row = vcx.debug_bounds("ws-0").expect("the ask drawn");
        let yes = vcx.debug_bounds("ws-0-yes").expect("Accept drawn");
        assert!(row.right() <= needs.right() && yes.right() <= needs.right(), "{row:?} and {yes:?} inside {needs:?}");
        assert!(yes.top() > vcx.debug_bounds("ws-0-lead").unwrap().bottom(), "the pills sit under the words at 720 px");
        let (joining, line) = (vcx.debug_bounds("ws-1").unwrap(), vcx.debug_bounds("ws-1-line").unwrap());
        assert!(joining.bottom() - line.bottom() <= gpui::px(sp_6 + 1.), "nothing to press, so no empty strip under the words: {line:?} in {joining:?}");

        vcx.simulate_click(yes.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        let dismiss = vcx.debug_bounds("ws-2-dismiss").expect("Dismiss drawn");
        vcx.simulate_click(dismiss.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        let states = vcx.update(|_, cx| state(cx).ws.iter().map(|a| a.state.clone()).collect::<Vec<_>>());
        assert_eq!(states, ["joining", "joining"], "Accept joins, Dismiss takes the withdrawn one away");
    }

    /// Stage what waits (no node) and draw Settings > People at a desktop width.
    fn people_with<'a>(cx: &'a mut TestAppContext, joins: &[&str], invite: bool) -> &'a mut gpui::VisualTestContext {
        cx.update(nova_kit::theme::init);
        cx.update(|cx| {
            let s = state(cx);
            (s.read, s.consent) = (true, true);
            for n in joins {
                s.joins.push(Join { request: (*n).into(), key: String::new(), name: (*n).into(), fingerprint: "7F3A 91C2 0D5E 66B1".into(), chat: None, where_: "Friend code".into(), at: None });
            }
            if invite {
                s.invitations.push(Invitation { chat_id: "c1".into(), title: "focus room".into(), by_name: "Jordan Lee".into(), by_key: String::new(), expires_at: 0, at: None });
            }
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("people".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
        vcx.run_until_parked();
        vcx
    }

    /// What waits for a yes shows in the
    /// sidebar's needs-you line, which opens the inbox with each ask and its Decline and Accept inline; an answer there
    /// takes the ask away. No full-screen page is needed to answer.
    #[gpui::test]
    fn asks_wait_in_the_sidebar_inbox_and_are_answered_there(cx: &mut TestAppContext) {
        let vcx = people_with(cx, &["Ana Kim"], true);
        vcx.update(|_, cx| publish_requests(cx));
        vcx.run_until_parked();
        let words = vcx.debug_bounds("sb-working-words").expect("the needs-you line shows");
        assert!(vcx.debug_bounds("sb-working").is_some_and(|b| b.bottom() <= vcx.debug_bounds("profile").unwrap().top() + gpui::px(1.)), "it sits on the profile row");
        vcx.simulate_click(words.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert!(vcx.update(|_, cx| overlays::is_open(nova_shell::sidebar::INBOX, cx)), "the inbox opens");
        // The layer places a popover once it has measured it, a frame after it opens.
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("sb-inbox-0").is_some() && vcx.debug_bounds("sb-inbox-1").is_some(), "the friend request and the invitation");
        assert!(vcx.debug_bounds("sb-inbox-2").is_none());
        let inbox = vcx.debug_bounds(nova_shell::sidebar::INBOX).unwrap();
        for sel in ["sb-inbox-0-no", "sb-inbox-0-yes", "sb-inbox-1-yes", "sb-inbox-0-text"] {
            let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
            assert!(b.left() >= inbox.left() && b.right() <= inbox.right() + gpui::px(0.5), "{sel} stays inside the inbox ({b:?} in {inbox:?})");
        }
        let yes = vcx.debug_bounds("sb-inbox-0-yes").unwrap();
        vcx.simulate_click(yes.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(vcx.update(|_, cx| cx.try_global::<nova_shell::sidebar::Requests>().map(|r| r.0.len())), Some(1), "Ana's ask is answered");
        assert!(vcx.debug_bounds("sb-inbox-1").is_none() && vcx.debug_bounds("sb-inbox-0").is_some(), "one ask left in the inbox");
    }

    /// The inbox's words are the Needs you rows' words, and each ask's id says how it is answered.
    #[test]
    fn requests_read_as_the_asks_say() {
        let j = Join { request: "r1".into(), key: "k".into(), name: "Ana Kim".into(), fingerprint: "3f2a 9c01 77de".into(), chat: None, where_: "Friend code".into(), at: None };
        let inv = Invitation { chat_id: "c9".into(), title: "focus room".into(), by_name: "Jordan Lee".into(), by_key: String::new(), expires_at: 0, at: None };
        let r = requests_of(&[j], &[inv], &[], &[]);
        assert_eq!(r.iter().map(|r| (r.id.to_string(), r.text.to_string(), r.initials.to_string())).collect::<Vec<_>>(), [
            ("join:r1".to_string(), "Ana Kim wants to be your friend".to_string(), "AK".to_string()),
            ("inv:c9".to_string(), "Jordan Lee invites you to focus room".to_string(), "JL".to_string()),
        ]);
        // Contract change: a neutral line, how it reached you; no friend-or-not on the row.
        assert_eq!([r[0].line.as_ref(), r[1].line.as_ref()], ["Used your friend code", "Room invitation"]);
        assert!(r.iter().all(|r| !r.line.contains("Key") && !r.line.contains("friends")), "no key, no friend-or-not");
        // A friend's key asking to be a friend again is no request: they are listed once, under Friends.
        let friend = alex();
        let again = Join { request: "r2".into(), key: friend.key.clone(), name: friend.name.clone(), fingerprint: String::new(), chat: None, where_: "Friend code".into(), at: None };
        assert!(requests_of(&[again], &[], std::slice::from_ref(&friend), &[]).is_empty(), "a friend asking again waits nowhere");
    }

    /// 1047: with the peer-chats notice up, at 720 px and at full width, the notice and Add friend stay inside the
    /// Friends card and the notice's words wrap. Contract change (full auto, Dec 4): the notice is one line under Add
    /// friend with no Accept of its own; the first Add friend press accepts it.
    #[gpui::test]
    fn the_notice_and_the_code_pills_stay_inside_the_card(cx: &mut TestAppContext) {
        cx.update(nova_kit::theme::init);
        cx.update(|cx| {
            let s = state(cx);
            (s.read, s.consent) = (true, false);
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("people".into()), Chrome::Mac));
        for w in [nova_kit::units::WINDOW_MIN_W, 1404.] {
            vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(1064.)));
            vcx.run_until_parked();
            // Contract change (open rows, Nov 22): Friends is an open section; its controls stay inside it.
            let card = vcx.debug_bounds("people-friends").expect("the Friends section");
            for el in ["people-notice-text", "people-join"] {
                let b = vcx.debug_bounds(el).unwrap_or_else(|| panic!("{el} drawn at {w}"));
                assert!(b.right() <= card.right() && b.left() >= card.left(), "{el} at {w} px: {b:?} outside the card {card:?}");
            }
            assert!(vcx.debug_bounds("people-accept").is_none(), "no Accept of its own at {w} px");
            let (text, add) = (vcx.debug_bounds("people-notice-text").unwrap(), vcx.debug_bounds("people-join").unwrap());
            assert!(text.top() >= add.bottom(), "at {w} px the notice is under Add friend: {text:?} vs {add:?}");
            if w < 1000. {
                assert!(f32::from(text.size.height) > 24., "at {w} px the notice wraps onto more lines: {text:?}");
            }
            let win = vcx.update(|window, _| window.viewport_size().width);
            assert!(card.right() <= win, "the card fits the {w} px window");
        }
    }

    /// S7: on a computer that has not accepted the peer-chats notice, the first Add friend press accepts it and opens
    /// the sheet; nothing else is asked. The control: before the press nothing runs.
    #[gpui::test]
    fn the_first_add_friend_press_accepts_the_notice_and_opens_the_sheet(cx: &mut TestAppContext) {
        let net = MemNetwork::new();
        boot(cx, "first-add", &net);
        cx.update(|cx| assert!(nova_data::peers(cx).is_none(), "nothing runs before the press"));
        let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("people".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1064.)));
        vcx.run_until_parked();
        let add = vcx.debug_bounds("people-join").expect("Add friend drawn");
        vcx.simulate_click(add.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        vcx.update(|_, cx| {
            assert!(nova_data::peers(cx).is_some_and(|p| peers::consented(&p)), "the press accepted the notice");
            assert!(overlays::is_open("people-join-sheet", cx), "and opened Add friend");
        });
        assert!(vcx.debug_bounds("people-notice-text").is_none(), "the notice line is gone once accepted");
    }

    fn sel(s: String) -> &'static str {
        Box::leak(s.into_boxed_str())
    }

    /// People slice 2 (grok-ref section 5): Needs you leads the page; one 56 px row per ask whose title states the whole
    /// ask, Decline then the filled Accept at the right edge; a click on the row (not its pills) opens the confirm sheet;
    /// the Invite card is gone.
    #[gpui::test]
    fn needs_you_leads_with_one_clear_row_per_ask(cx: &mut TestAppContext) {
        let vcx = people_with(cx, &["Priya Shah", "Alex Kim", "Sam Ortiz"], true);
        let needs = vcx.debug_bounds("people-needs").expect("Needs you drawn");
        let friends = vcx.debug_bounds("people-friends").expect("Friends drawn");
        assert!(needs.top() < friends.top(), "Needs you is the first section");
        assert!(vcx.debug_bounds("people-auto-line").is_none() && vcx.debug_bounds("people-create-line").is_none(), "no Invite card on the page");
        assert_eq!(ANSWERS.last(), Some(&("yes", "Accept", true)), "the last answer is the filled Accept");
        let mut pills = vec![];
        for r in ["join-0", "join-1", "join-2", "inv-0"] {
            let b = vcx.debug_bounds(sel(r.into())).unwrap_or_else(|| panic!("{r} drawn"));
            assert!((f32::from(b.size.height) - NEEDS_H).abs() <= 1., "{r} is {} tall", f32::from(b.size.height));
            let (yes, no) = (vcx.debug_bounds(sel(format!("{r}-yes"))).expect("Accept"), vcx.debug_bounds(sel(format!("{r}-no"))).expect("Decline"));
            assert!(no.right() <= yes.left(), "{r}: Decline before Accept");
            let edge = f32::from(b.right() - yes.right());
            assert!((0. ..=16.).contains(&edge), "{r}: Accept {edge} px from the right edge");
            assert!((f32::from(yes.size.height) - nova_kit::controls::PillSize::Small.height()).abs() <= 1., "{r}: the small row pill");
            pills.push(yes);
        }
        for w in pills.windows(2) {
            assert!(f32::from(w[1].top() - w[0].bottom()) >= 16., "neighbouring pills breathe");
        }
        let title = vcx.debug_bounds("join-0-row-title").expect("the ask");
        // A pill answers and opens nothing; the row outside the pills opens the confirm sheet.
        let no = vcx.debug_bounds("join-0-no").unwrap();
        vcx.simulate_click(no.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert!(!vcx.update(|_, cx| overlays::is_open("people-ask", cx)), "Decline opens no sheet");
        vcx.simulate_click(gpui::point(title.left() + gpui::px(4.), title.center().y), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert!(vcx.update(|_, cx| overlays::is_open("people-ask", cx)), "the row opens the confirm sheet");
    }

    /// 939: each ask says how long ago it came, right of its lines before the pills; an ask whose record carries no
    /// time says none. Contract change: the age
    /// sits on the pills' centre line, no longer on the detail line.
    #[gpui::test]
    fn each_ask_says_how_long_ago_it_came(cx: &mut TestAppContext) {
        let vcx = people_with(cx, &["Priya Shah", "Alex Kim", "Sam Ortiz"], false);
        let now = nova_data::now_ms();
        vcx.update(|w, cx| {
            let s = state(cx);
            (s.joins[0].at, s.joins[1].at) = (Some(now - 12 * 60_000 - 30_000), Some(now - 2 * 86_400_000 - 30_000));
            w.refresh();
        });
        vcx.run_until_parked();
        for (r, age) in [("join-0", "12m"), ("join-1", "2d")] {
            let a = vcx.debug_bounds(sel(format!("{r}-age:{age}"))).unwrap_or_else(|| panic!("{r} says {age}"));
            let (detail, no) = (vcx.debug_bounds(sel(format!("{r}-row-detail"))).expect("the detail line"), vcx.debug_bounds(sel(format!("{r}-no"))).expect("Decline"));
            assert!(f32::from(a.center().y - no.center().y).abs() <= 1., "{r}: the age sits on the pills' centre line ({a:?} vs {no:?})");
            assert!(a.left() > detail.right() && a.right() <= no.left(), "{r}: right of the line, before the pills");
            let row = vcx.debug_bounds(sel(r.into())).unwrap();
            assert!((f32::from(row.size.height) - NEEDS_H).abs() <= 1., "{r} stays {NEEDS_H} tall");
        }
        assert!(vcx.debug_bounds("join-2-age").is_none(), "no time on the record, no age on the row");
    }

    /// A friend online reads "Online" once, in the row's right-hand mark; the second line keeps their status in words
    /// and says "Offline" only for one away with no status (the mark shows nothing then). The key's
    /// fingerprint never shows on the row ("available, 61af 93bf ..."); it lives in the row's details sheet.
    #[test]
    fn a_friend_online_reads_online_once() {
        let fp = "b166 1103 fcbb f446 d078 c209";
        let p = |online: bool, status: &str| Person { key: "k".into(), name: "Sam".into(), online, status: status.into(), fingerprint: fp.into() };
        assert_eq!(person_sub(&p(true, "available")), "Available");
        assert_eq!(person_sub(&p(true, "")), "");
        assert_eq!(person_sub(&p(false, "")), "Offline");
        assert_eq!(person_sub(&p(false, "Away")), "Away");
        assert_eq!(person_sub(&Person { fingerprint: String::new(), ..p(true, "") }), "");
    }

    fn alex() -> Person {
        Person { key: "5e1f0a".into(), name: "Alex Kim".into(), online: false, status: String::new(), fingerprint: "3f2a 9c01 77de 0b4e 51aa c2f0".into() }
    }

    /// The row's title says the whole ask in plain words; its line says how it reached you, in neutral words.
    /// Contract change: a friend request comes from someone who is not a friend yet, so whose key asks is said in the row's sheet ([`standing`], 839), never on the row.
    #[test]
    fn the_ask_reads_as_a_sentence() {
        let friend = alex();
        let j = Join { request: "r".into(), key: "77aa".into(), name: "Ana Kim".into(), fingerprint: friend.fingerprint.clone(), chat: None, where_: "Friend code".into(), at: None };
        assert_eq!(join_words(&j), ("Ana Kim wants to be your friend".to_string(), "Used your friend code".to_string()));
        let into = Join { chat: Some("c1".into()), where_: "chat c1".into(), ..j.clone() };
        assert_eq!(join_words(&into), ("Ana Kim wants to join chat c1".to_string(), "Join request".to_string()));
        assert_eq!(standing("", &[Person { key: String::new(), ..friend }], &[]), ("Not one of your friends".to_string(), true), "no key is no one's");
        assert_eq!(short("3f2a 9c01"), "3f2a 9c01");
    }

    /// An invitation's line is neutral too; whose key sent it is in its sheet (839), and its Accept is filled only for
    /// a known key.
    #[test]
    fn an_invitation_reads_plainly_and_knows_its_key() {
        let alex = Person { key: "ab12".into(), name: "Alex".into(), online: false, status: String::new(), fingerprint: String::new() };
        let inv = |by_name: &str, by_key: &str| Invitation { chat_id: "c1".into(), title: "focus room".into(), by_name: by_name.into(), by_key: by_key.into(), expires_at: 0, at: None };
        assert_eq!(invitation_words(&inv("Al", "ab12")), ("Al invites you to focus room".to_string(), "Room invitation".to_string()));
        let friends = std::slice::from_ref(&alex);
        assert!(known("ab12", friends, &[]) && known("ab12", &[], friends), "a friend's key, a teammate's key");
        assert!(!known("ff00", friends, &[]) && !known("", &[Person { key: String::new(), ..alex.clone() }], &[]), "another key, no key");
    }

    /// Alex is a saved friend; `name` asks to be one from `key` (Alex's fingerprint on screen either way). The row's
    /// sheet, opened by a click on the row.
    fn asked<'a>(cx: &'a mut TestAppContext, name: &str, key: String) -> &'a mut gpui::VisualTestContext {
        let vcx = people_with(cx, &[name], false);
        vcx.update(|w, cx| {
            let (s, friend) = (state(cx), alex());
            (s.joins[0].key, s.joins[0].fingerprint) = (key, friend.fingerprint.clone());
            // Into a chat: a friend's key asking to be a friend again is settled, not asked.
            (s.joins[0].chat, s.joins[0].where_) = (Some("c1".into()), "chat c1".into());
            s.people.friends = vec![friend];
            w.refresh();
        });
        vcx.run_until_parked();
        let title = vcx.debug_bounds("join-0-row-title").expect("the ask");
        vcx.simulate_click(gpui::point(title.left() + gpui::px(4.), title.center().y), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert!(vcx.update(|_, cx| overlays::is_open("people-ask", cx)), "the row opens its sheet");
        vcx
    }

    /// 839: the sheet says whose key asks, from the key: a friend's key reads as the name saved here, not the name
    /// the request carries, over the whole key under its label.
    #[gpui::test]
    fn a_friends_key_reads_as_the_name_saved_here(cx: &mut TestAppContext) {
        let friend = alex();
        let vcx = asked(cx, "Sasha", friend.key.clone());
        assert!(vcx.debug_bounds(sel(format!("people-ask-friend:Your friend {}", friend.name))).is_some(), "the saved name");
        assert!(vcx.debug_bounds(sel(format!("people-ask-key:Key {}", friend.fingerprint))).is_some(), "the key under its label");
    }

    /// 839, the impostor: a friend's name on a key that is not that friend's is "Not one of your friends", in the
    /// kit's caution tone.
    #[gpui::test]
    fn a_friends_name_on_another_key_is_not_a_friend(cx: &mut TestAppContext) {
        let friend = alex();
        let vcx = asked(cx, &friend.name, format!("{}00", friend.key));
        assert!(vcx.debug_bounds("people-ask-caution:Not one of your friends").is_some(), "no friend, by the key");
        assert!(vcx.debug_bounds(sel(format!("people-ask-key:Key {}", friend.fingerprint))).is_some(), "the key under its label");
        let t = vcx.update(|_, cx| cx.theme().clone());
        assert!(tone(true, &t) == t.warn && tone(false, &t) != t.warn, "the caution is the kit's warn tone");
    }

    /// A sheet for `key` (Alex is a saved friend), then Enter: whether it is still open, and how often its action ran.
    fn enter_on_a_sheet(cx: &mut TestAppContext, key: String) -> (bool, usize) {
        let vcx = people_with(cx, &[], false);
        let ran = std::rc::Rc::new(std::cell::Cell::new(0));
        let n = ran.clone();
        vcx.update(|w, cx| {
            let friend = alex();
            let fingerprint = friend.fingerprint.clone();
            state(cx).people.friends = vec![friend];
            who_sheet("people-ask", "Sasha wants to be your friend".into(), &key, &fingerprint, "Accept", move |_, _| n.set(n.get() + 1), w, cx);
        });
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("people-ask-ok").is_some(), "the sheet drew its action");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        (vcx.update(|_, cx| overlays::is_open("people-ask", cx)), ran.get())
    }

    /// 839: under "Not one of your friends" Enter accepts nothing and the sheet stays; the person clicks the pill.
    #[gpui::test]
    fn enter_accepts_nothing_from_a_stranger(cx: &mut TestAppContext) {
        assert_eq!(enter_on_a_sheet(cx, format!("{}00", alex().key)), (true, 0), "still open, nothing accepted");
    }

    /// The control: on a friend's sheet Enter accepts, once, and the sheet closes.
    #[gpui::test]
    fn enter_accepts_a_friend(cx: &mut TestAppContext) {
        assert_eq!(enter_on_a_sheet(cx, alex().key), (false, 1));
    }

    /// Contract change: no row
    /// leads its line with the caution, a join and an invitation alike. 839 stays in the pills and the sheet: a
    /// stranger's Accept is the quiet pill, a known key's the filled one, and the row is as tall either way.
    #[gpui::test]
    fn no_row_leads_with_a_caution_and_a_strangers_accept_is_quiet(cx: &mut TestAppContext) {
        let vcx = people_with(cx, &["Sasha"], true);
        for r in ["join-0", "inv-0"] {
            assert!(vcx.debug_bounds(sel(format!("{r}-row-detail-lead:Not one of your friends."))).is_none(), "{r}: no caution on the row");
            assert!(vcx.debug_bounds(sel(format!("{r}-yes:quiet"))).is_some(), "{r}: a stranger's Accept is quiet");
        }
        let tall = vcx.debug_bounds("join-0-row").unwrap().size.height;
        vcx.update(|w, cx| {
            let s = state(cx);
            (s.joins[0].key, s.invitations[0].by_key) = (alex().key, alex().key);
            s.people.teammates = vec![alex()];
            w.refresh();
        });
        vcx.run_until_parked();
        for r in ["join-0", "inv-0"] {
            assert!(vcx.debug_bounds(sel(format!("{r}-yes:filled"))).is_some(), "{r}: a teammate's Accept is filled");
        }
        assert_eq!(vcx.debug_bounds("join-0-row").unwrap().size.height, tall, "the row keeps its height");
    }

    /// The time sits on the pills' centre line; a room invitation leads with the room's icon;
    /// a friend's disc is an ask's size and starts its text at the same edge; a 60-character name ends inside its row,
    /// before its time and pills.
    #[gpui::test]
    fn asks_and_friends_share_one_rhythm(cx: &mut TestAppContext) {
        let vcx = people_with(cx, &[LONG_NAME], true);
        let now = nova_data::now_ms();
        vcx.update(|w, cx| {
            let s = state(cx);
            (s.joins[0].at, s.invitations[0].at) = (Some(now - 2 * 60_000), Some(now - 5 * 60_000));
            s.people.friends = vec![alex(), Person { key: "long".into(), name: LONG_NAME.into(), ..alex() }];
            w.refresh();
        });
        vcx.run_until_parked();
        let mid = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.center().y);
        for r in ["join-0", "inv-0"] {
            let (age, yes) = (vcx.debug_bounds(sel(format!("{r}-age"))).expect("the age"), vcx.debug_bounds(sel(format!("{r}-yes"))).expect("Accept"));
            assert!((mid(age) - mid(yes)).abs() <= 1., "{r}: the time on the pills' centre line ({age:?} vs {yes:?})");
        }
        assert!(vcx.debug_bounds("inv-0-room").is_some() && vcx.debug_bounds("inv-0-lead").is_none(), "a room invitation leads with the room");
        let (ask, friend) = (vcx.debug_bounds("join-0-lead").expect("the ask's disc"), vcx.debug_bounds("friend-0-lead").expect("the friend's disc"));
        assert_eq!(ask.size, friend.size, "one avatar size");
        assert!((f32::from(friend.size.width) - AVATAR).abs() < 0.5, "{friend:?}");
        let (ask_t, friend_t) = (vcx.debug_bounds("join-0-row-title").unwrap(), vcx.debug_bounds("friend-0-title").or_else(|| vcx.debug_bounds("friend-0-row-title")).expect("the friend's name"));
        assert!((f32::from(ask_t.left()) - f32::from(friend_t.left())).abs() < 0.5, "one text edge: {ask_t:?} {friend_t:?}");
        let (title, age, row) = (vcx.debug_bounds("join-0-row-title").unwrap(), vcx.debug_bounds("join-0-age").unwrap(), vcx.debug_bounds("join-0").unwrap());
        assert!(title.right() <= age.left() && title.bottom() <= row.bottom() && title.top() >= row.top(), "the long ask ends before its time: {title:?} {age:?}");
        let (long, remove) = (vcx.debug_bounds("friend-1-title").or_else(|| vcx.debug_bounds("friend-1-row-title")).expect("the long friend"), vcx.debug_bounds("friend-1").unwrap());
        assert!(long.right() <= remove.right() && long.top() >= remove.top() && long.bottom() <= remove.bottom(), "the long friend stays in its row");
    }

    /// In the inbox a 60-character name takes at most two lines, ending in an ellipsis, so its answers keep their
    /// place; a room invitation leads with the room's icon, so it reads as one at a glance.
    #[gpui::test]
    fn the_inbox_clamps_a_long_ask_and_marks_a_room(cx: &mut TestAppContext) {
        let vcx = people_with(cx, &["Mia", LONG_NAME], true);
        vcx.update(|_, cx| publish_requests(cx));
        vcx.run_until_parked();
        let words = vcx.debug_bounds("sb-working-words").expect("the needs-you line");
        vcx.simulate_click(words.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        let (one, long) = (vcx.debug_bounds("sb-inbox-0-text").expect("one line"), vcx.debug_bounds("sb-inbox-1-text").expect("the long ask"));
        assert!(f32::from(long.size.height) <= 2. * f32::from(one.size.height) + 1., "two lines at most: {long:?} vs {one:?}");
        assert!(vcx.debug_bounds("sb-inbox-2-room").is_some() && vcx.debug_bounds("sb-inbox-2-face").is_none(), "the invitation leads with its room");
        assert!(vcx.debug_bounds("sb-inbox-0-face").is_some(), "a person's ask leads with their disc");
    }

    /// An ask's answers in the inbox are two icon buttons, the X then the check, at the card's right on the title's
    /// line: the card has no row of buttons under its words. The X says no and the check says yes, to the ask's id.
    #[gpui::test]
    fn the_inbox_answers_are_an_x_and_a_check_on_the_asks_line(cx: &mut TestAppContext) {
        static HEARD: std::sync::Mutex<Vec<(String, bool)>> = std::sync::Mutex::new(Vec::new());
        fn record(id: &str, yes: bool, _: &mut Window, _: &mut App) {
            HEARD.lock().unwrap().push((id.to_string(), yes));
        }
        let vcx = people_with(cx, &["Mia"], false);
        vcx.update(|_, cx| publish_requests(cx));
        nova_shell::sidebar::on_answer(record);
        vcx.run_until_parked();
        let words = vcx.debug_bounds("sb-working-words").expect("the needs-you line");
        vcx.simulate_click(words.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        let mut at = |sel: &'static str| vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
        let (card, text, line, no, yes) = (at("sb-inbox-0"), at("sb-inbox-0-text"), at("sb-inbox-0-line"), at("sb-inbox-0-no"), at("sb-inbox-0-yes"));
        let side = gpui::px(28.);
        assert_eq!([no.size.width, no.size.height, yes.size.width, yes.size.height], [side; 4], "two icon buttons, no words: {no:?} {yes:?}");
        assert!(text.right() <= no.left() && no.right() <= yes.left() && yes.right() <= card.right(), "at the card's right, the X then the check: {text:?} {no:?} {yes:?}");
        assert!(no.top() == yes.top() && no.top() < text.bottom() && no.bottom() > text.top(), "on the title's line: {no:?} vs {text:?}");
        assert!(card.bottom() - line.bottom().max(yes.bottom()) <= gpui::px(9.), "no row of buttons under the words: {card:?} {line:?}");
        vcx.simulate_click(no.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        vcx.simulate_click(yes.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(*HEARD.lock().unwrap(), [("join:Mia".to_string(), false), ("join:Mia".to_string(), true)], "the X declines and the check accepts");
    }

    /// A computer's ask shows the whole pairing number in the inbox, all six groups: the person compares it with the
    /// other screen, so it is never shortened or cut. Under the title, inside the card, it says what to check and then
    /// the number on a line of its own (it wraps, never cuts, at a larger text size). Checked at the default window
    /// and sidebar width.
    #[gpui::test]
    fn a_computers_ask_shows_the_whole_number_in_the_inbox(cx: &mut TestAppContext) {
        const NUMBER: &str = "3f2a 9c01 77de 0b4e 51aa c2f0";
        let vcx = people_with(cx, &[], false);
        let ask = |request: &str, name: &str| DeviceJoin { request: request.into(), name: name.into(), pair_number: NUMBER.into(), kind: Default::default(), at: None };
        let listed = device_requests(&[ask("r1", "Ana's MacBook Air")], &[ask("r2", "Studio")]);
        for r in &listed {
            assert!(r.line.contains(NUMBER), "all six groups are in the ask's line: {:?}", r.line);
        }
        vcx.update(|_, cx| nova_shell::sidebar::set_requests(listed, cx));
        vcx.run_until_parked();
        let words = vcx.debug_bounds("sb-working-words").expect("the needs-you line");
        vcx.simulate_click(words.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        vcx.update(|w, _| w.refresh());
        vcx.run_until_parked();
        for i in 0..2 {
            let mut at = |part: &str| vcx.debug_bounds(Box::leak(format!("sb-inbox-{i}{part}").into_boxed_str())).unwrap_or_else(|| panic!("sb-inbox-{i}{part} is drawn"));
            let (card, text, line) = (at(""), at("-text"), at("-line"));
            assert!(line.left() == text.left() && line.right() <= card.right(), "the number's line starts at the words and stays inside the card: {line:?} in {card:?}");
            // The answers sit beside the title now, so the line has the card's width under it.
            assert!(line.top() >= text.bottom() && line.bottom() <= card.bottom(), "under the title: {line:?} vs {text:?}");
            let one = nova_kit::typeface::line_px(Role::CAPTION);
            assert!(f32::from(line.size.height) <= 2. * one + 0.5, "what to check, then the six groups whole on a line of their own: {line:?}");
        }
    }

    /// A friend's key asking to be a friend is
    /// settled, not listed; on a node it is answered yes. Another key under a friend's name still asks.
    #[test]
    fn a_friend_asking_again_is_settled() {
        let friend = alex();
        let ask = |key: &str| Join { request: key.into(), key: key.into(), name: friend.name.clone(), fingerprint: String::new(), chat: None, where_: "Friend code".into(), at: None };
        let left = settle_known(None, vec![ask(&friend.key), ask("other")], std::slice::from_ref(&friend));
        assert_eq!(left.iter().map(|j| j.key.as_str()).collect::<Vec<_>>(), ["other"]);
        let into = Join { chat: Some("c1".into()), ..ask(&friend.key) };
        assert_eq!(settle_known(None, vec![into], std::slice::from_ref(&friend)).len(), 1, "a friend joining a chat still asks");
    }

    /// Bo, a friend, invites us into a chat he hosts (a real node on each side); with `stranger` we then remove him
    /// from our friends, and the invitation still waits. The invitation's row on People, its sheet opened by a click on
    /// the row, then Enter: whether the sheet is still open, the invitations still waiting, and where the app is.
    fn enter_on_an_invitation(cx: &mut TestAppContext, tag: &str, stranger: bool) -> (bool, usize, Route) {
        let net = MemNetwork::new();
        boot(cx, tag, &net);
        let p = cx.update(|cx| nova_data::accept_peers(cx).unwrap());
        let root = nova_data::testing::TestDir::new(format!("nova-people-{tag}-{}", std::process::id()));
        let mut bo = other(&net, root.path(), "Bo");
        befriend(&p, &mut bo, cx);
        let (now, ours) = (now_ms(), p.with(|m| Ok(m.key().to_hex())).unwrap());
        bo.m.host_chat("c1", "Editor", None, &[], Mode::Auto, None, now).expect("host");
        bo.m.invite_to_chat("c1", &ours, now).expect("invite");
        until(&mut bo.m, "the invitation reaches us", |_| !peers::invitations(&p).is_empty());
        let (key, fingerprint) = (bo.m.key().to_hex(), bo.m.key().fingerprint());
        assert_eq!(peers::invitations(&p)[0].by_key, key, "the invitation carries the inviter's key");
        if stranger {
            assert_eq!(peers::unfriend(&p, &key), Ok(true));
        }
        let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("people".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
        vcx.run_until_parked();
        let title = vcx.debug_bounds("inv-0-row-title").expect("the invitation's row");
        vcx.simulate_click(gpui::point(title.left() + gpui::px(4.), title.center().y), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert!(vcx.update(|_, cx| overlays::is_open("people-ask", cx)), "the row opens its sheet");
        let who = if stranger { "people-ask-caution:Not one of your friends" } else { "people-ask-friend:Your friend Bo" };
        assert!(vcx.debug_bounds(who).is_some(), "the friend-or-not sheet says whose key invites");
        assert!(vcx.debug_bounds(sel(format!("people-ask-key:Key {fingerprint}"))).is_some(), "the inviter's key under its label");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        (vcx.update(|_, cx| overlays::is_open("people-ask", cx)), peers::invitations(&p).len(), nova.read_with(vcx, |v, _| v.route.clone()))
    }

    /// 839: a stranger's invitation opens the friend-or-not sheet under the caution, and Enter accepts nothing: the
    /// sheet stays, the invitation still waits and the app stays on People.
    #[gpui::test]
    fn enter_accepts_no_invitation_from_a_stranger(cx: &mut TestAppContext) {
        // Contract change (ui-w20): People is a page of its own, so the app stays on that page.
        assert_eq!(enter_on_an_invitation(cx, "inv-stranger", true), (true, 1, Route::Page("people".into())));
    }

    /// The control: a friend's invitation accepts on Enter, and the app opens the chat.
    #[gpui::test]
    fn enter_accepts_a_friends_invitation(cx: &mut TestAppContext) {
        assert_eq!(enter_on_an_invitation(cx, "inv-friend", false), (false, 0, Route::Channel("peer:c1".into())));
    }

    /// 839: a stranger's row answers with two quiet pills (Accept is no default); a friend's and a teammate's Accept
    /// stays the filled pill. Decline is quiet either way.
    #[gpui::test]
    fn a_strangers_accept_is_the_quiet_pill(cx: &mut TestAppContext) {
        let vcx = people_with(cx, &["Sasha"], true);
        let drawn = |vcx: &mut gpui::VisualTestContext, s: &str| vcx.debug_bounds(sel(s.into())).is_some();
        for r in ["join-0", "inv-0"] {
            assert!(drawn(vcx, &format!("{r}-yes:quiet")) && !drawn(vcx, &format!("{r}-yes:filled")), "{r}: a stranger's Accept is quiet");
            assert!(drawn(vcx, &format!("{r}-no:quiet")), "{r}: Decline is quiet");
        }
        for (friends, mates) in [(vec![alex()], vec![]), (vec![], vec![alex()])] {
            vcx.update(|w, cx| {
                let s = state(cx);
                (s.joins[0].key, s.invitations[0].by_key) = (alex().key, alex().key);
                // Into a chat: a friend's key asking to be a friend again is settled, not asked.
                (s.joins[0].chat, s.joins[0].where_) = (Some("c1".into()), "chat c1".into());
                (s.people.friends, s.people.teammates) = (friends, mates);
                w.refresh();
            });
            vcx.run_until_parked();
            for r in ["join-0", "inv-0"] {
                assert!(drawn(vcx, &format!("{r}-yes:filled")) && !drawn(vcx, &format!("{r}-yes:quiet")), "{r}: a known key's Accept is filled");
                assert!(drawn(vcx, &format!("{r}-no:quiet")), "{r}: Decline is quiet");
            }
        }
    }

    /// 839: a teammate's key is no stranger's: "In your workspace: <name>" with no caution, from the key and never
    /// from the name; a saved friend's name wins when the key is both.
    #[test]
    fn a_teammates_key_reads_as_in_your_workspace() {
        let mate = alex();
        assert_eq!(standing(&mate.key, &[], std::slice::from_ref(&mate)), ("In your workspace: Alex Kim".to_string(), false));
        assert_eq!(standing(&format!("{}00", mate.key), &[], std::slice::from_ref(&mate)), ("Not one of your friends".to_string(), true), "a teammate's name on another key");
        assert!(standing("", &[], &[Person { key: String::new(), ..mate.clone() }]).1, "no key is no one's");
        assert_eq!(standing(&mate.key, &[Person { name: "Al".into(), ..mate.clone() }], std::slice::from_ref(&mate)).0, "Your friend Al");
        let inv = Invitation { chat_id: "c1".into(), title: "focus room".into(), by_name: "Anyone".into(), by_key: mate.key.clone(), expires_at: 0, at: None };
        // Contract change: the row's line is neutral; the teammate's standing shows as the filled Accept.
        assert_eq!(invitation_words(&inv).1, "Room invitation");
        assert!(known(&inv.by_key, &[], std::slice::from_ref(&mate)));
    }

    /// With nothing waiting, Needs you is not drawn at all.
    #[gpui::test]
    fn needs_you_is_absent_when_nothing_waits(cx: &mut TestAppContext) {
        let vcx = people_with(cx, &[], false);
        assert!(vcx.debug_bounds("people-friends").is_some(), "the page drew");
        assert!(vcx.debug_bounds("people-needs").is_none(), "no Needs you while nothing waits");
        assert!(vcx.debug_bounds("join-0").is_none() && vcx.debug_bounds("inv-0").is_none());
    }

    /// Contract change: the Friends
    /// header holds one 28 px Add friend pill (48 px header), and its sheet holds both ways in. You type their name
    /// or code, or you share a code of yours, which says in words what it does and how long it lasts. Auto-accept goes
    /// with the code.
    #[gpui::test]
    fn add_friend_is_one_sheet_that_also_shares_a_code(cx: &mut TestAppContext) {
        let vcx = people_with(cx, &[], false);
        let friends = vcx.debug_bounds("people-friends").expect("Friends drawn");
        let join = vcx.debug_bounds("people-join").expect("Add friend drawn");
        assert!(join.top() >= friends.top() && join.bottom() <= friends.top() + gpui::px(48.), "Add friend sits in the Friends header");
        assert!((f32::from(join.size.height) - nova_kit::controls::PillSize::Small.height()).abs() <= 1., "Add friend is the small pill");
        assert!(vcx.debug_bounds("people-create").is_none(), "no second Create a code door");
        vcx.simulate_click(join.center(), gpui::Modifiers::none());
        vcx.run_until_parked();
        assert!(vcx.update(|_, cx| overlays::is_open("people-join-sheet", cx)), "Add friend opens its sheet");
        let sheet = vcx.debug_bounds("people-join-sheet-dialog").expect("the sheet");
        for id in ["people-join-sheet-ok", "people-share-line", "people-create-code", "people-auto-line"] {
            let b = vcx.debug_bounds(id).unwrap_or_else(|| panic!("{id} in the sheet"));
            assert!(b.left() >= sheet.left() && b.right() <= sheet.right() && b.bottom() <= sheet.bottom(), "{id} inside the sheet: {b:?} {sheet:?}");
        }
        let said = vcx.debug_bounds(sel(format!("people-share-words:{SHARE_WORDS}"))).expect("the share line says what the code does");
        let (create, field) = (vcx.debug_bounds("people-create-code").unwrap(), vcx.debug_bounds("people-auto-line-title").expect("Auto-accept's words"));
        assert!(said.right() <= create.left() && said.right() <= sheet.right(), "the words wrap before Create a code: {said:?} {create:?}");
        assert!((f32::from(field.left()) - f32::from(said.left())).abs() < 0.5, "Auto-accept's words start on the share words' edge: {field:?} {said:?}");
        assert!(SHARE_WORDS.contains("once") && SHARE_WORDS.contains("24 hours"), "{SHARE_WORDS}");
    }

    /// 839 item 4: at the 720 px minimum window the page reflows instead of scrolling sideways. The header's two code
    /// pills, each ask's age and pills and the friend's row lie inside the column and the window, no two of a group
    /// overlap, and the answers sit under the ask's two lines, which keep the row's width.
    #[gpui::test]
    fn people_fits_at_720(cx: &mut TestAppContext) {
        let vcx = people_with(cx, &["Priya Shah", "Alex Kim"], true);
        let now = nova_data::now_ms();
        vcx.update(|_, cx| {
            let s = state(cx);
            (s.joins[0].at, s.joins[1].at, s.invitations[0].at) = (Some(now - 12 * 60_000 - 30_000), Some(now - 2 * 86_400_000 - 30_000), Some(now - 5 * 60_000 - 30_000));
            s.people.friends = vec![alex()];
        });
        vcx.simulate_resize(gpui::size(gpui::px(nova_kit::units::WINDOW_MIN_W), gpui::px(1064.)));
        vcx.run_until_parked();
        let column = vcx.debug_bounds("settings-column").expect("the page's column");
        assert!(f32::from(column.right()) <= nova_kit::units::WINDOW_MIN_W, "the column ends inside the window: {column:?}");
        let mut groups: Vec<Vec<&'static str>> = vec![vec!["people-join"], vec!["friend-0"]];
        for (r, age) in [("join-0", "12m"), ("join-1", "2d"), ("inv-0", "5m")] {
            groups.push(vec![sel(format!("{r}-row-title")), sel(format!("{r}-row-detail")), sel(format!("{r}-age:{age}")), sel(format!("{r}-no")), sel(format!("{r}-yes"))]);
            let (detail, no, row) = (vcx.debug_bounds(sel(format!("{r}-row-detail"))).unwrap(), vcx.debug_bounds(sel(format!("{r}-no"))).unwrap(), vcx.debug_bounds(sel(r.into())).unwrap());
            assert!(no.top() >= detail.bottom(), "{r}: the pills sit under the two lines ({no:?} vs {detail:?})");
            assert!(no.bottom() <= row.bottom(), "{r}: the pills are inside their row");
        }
        for g in &groups {
            let b: Vec<_> = g.iter().map(|id| vcx.debug_bounds(id).unwrap_or_else(|| panic!("{id} drawn"))).collect();
            for (i, (id, x)) in g.iter().zip(&b).enumerate() {
                assert!(x.size.width > gpui::px(0.) && x.left() >= column.left() && x.right() <= column.right(), "{id} lies inside the column: {x:?} in {column:?}");
                for (other, y) in g.iter().zip(&b).skip(i + 1) {
                    assert!(!x.intersects(y), "{id} and {other} overlap: {x:?} {y:?}");
                }
            }
        }
    }
    /// The Relay section on the person's data: Save stores a good URL and says why for a bad one, leaving the stored
    /// URL as it was.
    #[gpui::test]
    fn the_relay_url_saves_and_a_bad_one_is_refused(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("relay-url");
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(booted, cx);
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("people".into()), Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1400.)));
        vcx.run_until_parked();
        let api = vcx.update(|_, cx| nova_data::api(cx).unwrap());
        assert_eq!(api.relay_url().unwrap(), None);
        let click = |vcx: &mut gpui::VisualTestContext, id: &'static str| {
            let b = vcx.debug_bounds(id).unwrap_or_else(|| panic!("{id} drawn"));
            vcx.simulate_click(gpui::point(b.left() + gpui::px(4.), b.top() + gpui::px(4.)), gpui::Modifiers::none());
            vcx.run_until_parked();
        };
        // the relay waits behind Advanced.
        assert!(vcx.debug_bounds("relay-save").is_none(), "the relay is closed until Advanced opens it");
        // A disclosure, not a heading: its chevron points right, then down once open.
        assert!(vcx.debug_bounds("people-advanced-chevron:right").is_some(), "closed: the chevron points right");
        click(vcx, "people-advanced");
        assert!(vcx.debug_bounds("people-advanced-chevron:down").is_some(), "open: the chevron points down");
        let field = vcx.update(|_, cx| relay(cx).url);
        vcx.update(|_, cx| field.update(cx, |f, cx| f.set_text("https://relay.example.com", cx)));
        click(vcx, "relay-save");
        assert_eq!(api.relay_url().unwrap().as_deref(), Some("https://relay.example.com"));
        vcx.update(|_, cx| field.update(cx, |f, cx| f.set_text("http://example.com", cx)));
        click(vcx, "relay-save");
        assert_eq!(api.relay_url().unwrap().as_deref(), Some("https://relay.example.com"), "http off this computer is refused");
        let toasts = vcx.update(|_, cx| overlays::layer(cx).read(cx).toast_texts_with_details());
        assert!(toasts.iter().any(|t| t.contains("Could not save")), "{toasts:?}");
    }
}
