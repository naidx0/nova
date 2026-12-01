//! Send to (docs/plans/pages-share-plan.md, slice 4): a Page, or a message's words, goes to a Pilot's DM or a group
//! chat from one menu. The store does the copying (core `share`); this lists where it can go and says where it went.
use gpui::{div, AppContext, App, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::text_area::{AreaStyle, TextArea};
use nova_kit::controls::{dialog, hover_mix, hover_state, mix, fade_listener};
use nova_kit::overlays::{Align, Lead, MenuEntry, MenuItem, Placement, Rect, Side, Toast};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{hair, radius, sp_4, sp_6};
use nova_kit::{u, ActiveTheme};

/// What is being sent: artifact `key` of thread `from`, or words that came from thread `from`.
#[derive(Clone, Debug, PartialEq)]
pub enum Payload {
    Artifact { from: i64, key: String },
    Text { from: Option<i64>, text: String },
    /// A file on this computer (a chip for a file in the chat's folder that no artifact holds).
    File { from: i64, path: std::path::PathBuf },
}

impl Payload {
    /// The conversation it comes from, which the menu leaves out.
    pub fn from(&self) -> Option<i64> {
        match self {
            Payload::Artifact { from, .. } | Payload::File { from, .. } => Some(*from),
            Payload::Text { from, .. } => *from,
        }
    }
}

/// Where it can go: a Pilot (its DM made on the first send), a group chat's thread, or a chat with friends on other
/// computers (a peer chat, by id).
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    Pilot(String),
    Thread(i64),
    Peer(String),
    /// A coding thread's chat box: words wait there as its draft, quoted, for the person to send.
    Box(i64),
}

/// Where a send landed: a thread on this computer, or a peer chat the relay carries it to.
#[derive(Clone, Debug, PartialEq)]
pub enum Landed {
    Thread(i64),
    Peer(String),
}

/// One row of the menu.
#[derive(Clone)]
pub struct Target {
    pub name: SharedString,
    pub lead: Lead,
    pub to: To,
}

pub const MENU_W: f32 = 240.0;
/// How many coding threads the menu offers, newest first.
pub const CODE_MAX: usize = 5;
pub const LABEL: &str = "Send to";

/// The Pilots on this computer, then the group chats, never the conversation it comes from.
pub fn targets(skip: Option<i64>, cx: &App) -> Vec<Target> {
    let Some(api) = nova_data::api(cx) else {
        return if super::staged() { sample_targets() } else { Vec::new() };
    };
    let dm_of = |id: &str| {
        api.store
            .lock()
            .ok()
            .and_then(|s| nova_data::seq_shell::dm::dm_thread(&s, id))
    };
    let mut out: Vec<Target> = api
        .teammates_list(None)
        .unwrap_or_default()
        .iter()
        .filter(|t| t.device.is_none())
        .filter(|t| skip.is_none() || dm_of(&t.id) != skip)
        .map(|t| Target {
            name: t.name.clone().into(),
            lead: Lead::Mark(crate::real::mark_of(t)),
            to: To::Pilot(t.id.clone()),
        })
        .collect();
    let threads = api
        .store
        .lock()
        .ok()
        .and_then(|s| s.threads().ok())
        .unwrap_or_default();
    for g in crate::real::groups(&api, &threads) {
        let Some(t) = g.thread.filter(|t| Some(t.id) != skip) else {
            continue;
        };
        out.push(Target {
            name: g.chat.title.clone().into(),
            lead: Lead::Icon("users"),
            to: To::Thread(t.id),
        });
    }
    // The newest coding threads, whose words wait in their chat box.
    let code = crate::real::sidebar(&api).sections.into_iter().flat_map(|s| s.channels).filter(|c| c.kind.is_code());
    for c in code.filter_map(|c| Some((crate::real::thread_id(&c.key)?, c.name))).filter(|(id, _)| Some(*id) != skip).take(CODE_MAX) {
        out.push(Target { name: c.1, lead: Lead::Icon("code"), to: To::Box(c.0) });
    }
    // The chats with friends on other computers, while the peer node runs (listing never starts it).
    if let Some(l) = api.live.get() {
        if let Some(p) = l.peers.get() {
            for c in nova_data::peers::chats(&l.data, p) {
                let name = if c.title.trim().is_empty() { "Chat".to_string() } else { c.title };
                out.push(Target { name: name.into(), lead: Lead::Icon("globe"), to: To::Peer(c.chat_id) });
            }
        }
    }
    out
}

/// What a reference scene's menu lists with no store behind it: the fixtures' Pilots, a group chat, a friend's chat.
fn sample_targets() -> Vec<Target> {
    use nova_kit::icons::Mark;
    let pilot = |m: Mark| Target { name: m.name().into(), lead: Lead::Mark(m), to: To::Pilot(m.name().to_lowercase()) };
    vec![
        pilot(Mark::Lead),
        pilot(Mark::Scout),
        pilot(Mark::Shipper),
        Target { name: "launch-film".into(), lead: Lead::Icon("users"), to: To::Thread(0) },
        Target { name: "Signup form".into(), lead: Lead::Icon("code"), to: To::Box(0) },
        Target { name: "Priya Shah".into(), lead: Lead::Icon("globe"), to: To::Peer("sample".into()) },
    ]
}

/// Sends `what` to `to` and says where it landed; `None` when nothing went (no store, no peer node, nothing to send).
pub fn deliver(what: &Payload, to: &To, cx: &App) -> Option<Landed> {
    match to {
        To::Peer(chat) => send_peer(what, chat, cx).map(|_| Landed::Peer(chat.clone())),
        _ => send(what, to, cx).map(Landed::Thread),
    }
}

/// `what` into peer chat `chat` over the relay: words as the person's quoted message, an artifact or a file as the
/// chat's shared file with the person's line.
fn send_peer(what: &Payload, chat: &str, cx: &App) -> Option<()> {
    use nova_data::sequence_core::share::{quoted, sent_line};
    let api = nova_data::api(cx)?;
    let p = api.live.get()?.peers.get()?.clone();
    let title_of = |id: i64| api.store.lock().ok()?.thread(id).ok().flatten().map(|t| t.title);
    match what {
        Payload::Text { from, text } => {
            if text.trim().is_empty() {
                return None;
            }
            let title = from.and_then(title_of);
            nova_data::peers::send(&p, chat, &quoted(text, title.as_deref()), vec![]).ok()
        }
        Payload::Artifact { from, key } => {
            let a = api.store.lock().ok()?.artifacts(*from).ok()?.into_iter().filter(|a| &a.key == key).max_by_key(|a| a.version)?;
            let ext = match a.kind.as_str() {
                "html" => "html",
                "page" => "json",
                _ if a.language == "markdown" => "md",
                _ => "txt",
            };
            let path = super::products::artifact_file(*from, &a.key, ext, &a.content, cx).ok()?;
            nova_data::peers::share(&p, chat, &path).ok()?;
            nova_data::peers::send(&p, chat, &sent_line(&a.title), vec![]).ok()
        }
        Payload::File { path, .. } => {
            let name = path.file_name()?.to_string_lossy().into_owned();
            nova_data::peers::share(&p, chat, path).ok()?;
            nova_data::peers::send(&p, chat, &sent_line(&name), vec![]).ok()
        }
    }
}

/// Sends `what` to `to` and says so in a toast: done, or that it could not go.
fn say(what: &Payload, to: &To, name: &SharedString, cx: &mut App) {
    let toast = match deliver(what, to, cx) {
        Some(Landed::Thread(thread)) => {
            super::forget_thread(thread, cx);
            Toast::done(format!("Sent to {name}"))
        }
        Some(Landed::Peer(_)) => Toast::done(format!("Sent to {name}")),
        None => Toast::error(format!("Could not send to {name}")),
    };
    nova_kit::overlays::toast(toast, cx);
}

/// Sends `what` to `to` on this computer: the thread it lands in, `None` when nothing went (no store, nothing to send,
/// or a peer chat, which [`deliver`] carries).
pub fn send(what: &Payload, to: &To, cx: &App) -> Option<i64> {
    let api = nova_data::api(cx)?;
    let thread = match to {
        To::Box(id) => {
            if let Payload::Text { from, text } = what {
                return to_box(&api, *id, from.and_then(|f| api.store.lock().ok()?.thread(f).ok().flatten()).map(|t| t.title), text);
            }
            *id
        }
        To::Thread(id) => *id,
        To::Pilot(id) => api.teammate_dm(id.clone(), None).ok()?["thread_id"].as_i64()?,
        To::Peer(_) => return None,
    };
    let s = api.store.lock().ok()?;
    let sent = match what {
        Payload::Artifact { from, key } => s.share_artifact(*from, key, thread).ok()?.map(|_| ()),
        Payload::Text { from, text } => {
            let title = from
                .and_then(|f| s.thread(f).ok().flatten())
                .map(|t| t.title);
            s.share_text(thread, text, title.as_deref())
                .ok()?
                .map(|_| ())
        }
        Payload::File { path, .. } => s.share_file(thread, path).ok()?.map(|_| ()),
    };
    sent.map(|_| thread)
}

/// `text`, quoted, at the end of coding thread `id`'s draft: its chat box holds it the next time it opens.
fn to_box(api: &nova_data::Api, id: i64, from: Option<String>, text: &str) -> Option<i64> {
    if text.trim().is_empty() {
        return None;
    }
    let key = crate::real::thread_key(id);
    let quote = nova_data::sequence_core::share::quoted(text, from.as_deref());
    let draft = match api.draft_get(&key).ok().flatten().filter(|d| !d.trim().is_empty()) {
        Some(d) => format!("{}\n\n{quote}\n", d.trim_end()),
        None => format!("{quote}\n"),
    };
    api.draft_set(&key, &draft).ok().map(|_| id)
}

/// The menu's rows for `what`; each sends and says so.
pub fn entries(what: Payload, skip: Option<i64>, cx: &App) -> Vec<MenuEntry> {
    rows(what, targets(skip, cx))
}

/// The menu's rows for `what` to the targets in `list`.
pub fn rows(what: Payload, list: Vec<Target>) -> Vec<MenuEntry> {
    if list.is_empty() {
        return vec![MenuEntry::Label("No one to send to yet".into())];
    }
    let mut out = vec![MenuEntry::Label(LABEL.into())];
    for (i, t) in list.into_iter().enumerate() {
        let (what, to, name) = (what.clone(), t.to.clone(), t.name.clone());
        out.push(MenuEntry::Item(
            MenuItem::new(format!("send-to-{i}"), t.lead, t.name).on_select(move |_, cx| say(&what, &to, &name, cx)),
        ));
    }
    out
}

/// Opens the menu under `anchor`.
pub fn open(what: Payload, skip: Option<i64>, anchor: Rect, window: &mut Window, cx: &mut App) {
    let rows = entries(what, skip, cx);
    nova_kit::overlays::open_menu(
        "send-to-menu",
        anchor,
        Placement::new(Side::Bottom, Align::End).gap(6.),
        MENU_W,
        rows,
        None,
        None,
        window,
        cx,
    );
}

/// The passage sheet's overlay id and width.
pub const PASSAGE: &str = "send-passage";
const PASSAGE_W: f32 = 520.0;
const PASSAGE_TOP: f32 = 96.0;
const PASSAGE_ROW_H: f32 = 36.0;
const PASSAGE_TEXT_MAX_H: f32 = 220.0;

/// What a passage sheet sends from `text` with `sel` highlighted: the highlighted words, or all of them when nothing
/// (or only space) is highlighted.
pub fn passage(text: &str, sel: std::ops::Range<usize>) -> String {
    let part = text.get(sel).unwrap_or_default();
    if part.trim().is_empty() {
        text.trim().to_string()
    } else {
        part.trim().to_string()
    }
}

/// Send to for a message (pages-share-plan slice 4, panes-plan slice 4): its words in a field, all highlighted, so
/// the person can narrow them to the passage they mean, then the people and Pilots to send it to. A row sends the
/// highlighted part (or everything when nothing is), quoted with where it came from.
pub fn open_passage(text: String, from: Option<i64>, window: &mut Window, cx: &mut App) -> Entity<TextArea> {
    let area: Entity<TextArea> = cx.new(|cx| {
        let mut a = TextArea::new("", AreaStyle::MESSAGE, cx);
        a.set_text(text.clone(), cx);
        a.select(0..text.len(), cx);
        a
    });
    let list = targets(from, cx);
    let focus = area.read(cx).focus_handle_ref().clone();
    let field_area = area.clone();
    let sheet = nova_kit::overlays::Overlay::sheet(PASSAGE, PASSAGE_TOP, PASSAGE_W, move |window, cx| {
        let t = cx.theme().clone();
        let field = div()
            .debug_selector(|| "send-passage-text".into())
            .max_h(u(PASSAGE_TEXT_MAX_H))
            .overflow_hidden()
            .p(u(sp_6))
            .rounded(u(radius::INPUT))
            .border(hair(0.5))
            .border_color(t.hairline)
            .child(area.clone());
        let mut rows = div().flex().flex_col();
        if list.is_empty() {
            rows = rows.child(label("No one to send to yet", Role::BODY, t.text3));
        }
        for (i, target) in list.iter().enumerate() {
            let id = gpui::ElementId::Name(format!("send-passage-{i}").into());
            let hs = hover_state(id.clone(), window, cx);
            let h = hover_mix(&hs, window, cx);
            let (area, to, name) = (area.clone(), target.to.clone(), target.name.clone());
            rows = rows.child(
                div()
                    .id(id)
                    .debug_selector(move || format!("send-passage-{i}"))
                    .h(u(PASSAGE_ROW_H))
                    .px(u(sp_4))
                    .flex()
                    .items_center()
                    .gap(u(sp_4))
                    .rounded(u(radius::ROW))
                    .bg(mix(gpui::transparent_black(), t.hover, h))
                    .cursor_pointer()
                    .on_hover(fade_listener(hs))
                    .on_click(move |_, window, cx| {
                        let (all, sel) = {
                            let a = area.read(cx);
                            (a.text().to_string(), a.selection())
                        };
                        let what = Payload::Text { from, text: passage(&all, sel) };
                        nova_kit::overlays::close(window, cx);
                        say(&what, &to, &name, cx);
                    })
                    .child(nova_kit::overlays::menu::lead(&target.lead, 16., t.text2, &t))
                    .child(label(target.name.clone(), Role::BODY, t.text1)),
            );
        }
        let line = Some(SharedString::from("Highlight the part to send, or send it all."));
        let body = dialog::body().pb(u(dialog::PAD)).child(field).child(rows);
        dialog::shell(PASSAGE, LABEL, line, body, div(), cx).into_any_element()
    });
    nova_kit::overlays::open(sheet, window, cx);
    window.focus(&focus, cx);
    field_area
}

/// What a chip opening `open` in thread `thread` sends: an artifact's copy (a published one, or the one that wrote
/// that file), else the file itself from the thread's folder. `None` for a chip that is no file (the canvas, Changes).
pub fn chip_payload(thread: i64, open: &str, cx: &App) -> Option<Payload> {
    if let Some(key) = open.strip_prefix("artifact/") {
        return Some(Payload::Artifact { from: thread, key: key.to_string() });
    }
    let rel = open.strip_prefix("file/")?;
    let api = nova_data::api(cx)?;
    let s = api.store.lock().ok()?;
    if let Some(a) = s.artifacts(thread).ok()?.into_iter().rev().find(|a| a.path == rel || a.key == rel) {
        return Some(Payload::Artifact { from: thread, key: a.key });
    }
    let p = std::path::Path::new(rel);
    let path = if p.is_absolute() {
        p.to_path_buf()
    } else {
        let t = s.thread(thread).ok()??;
        let folder = t.worktree.map(|w| w.path).filter(|p| !p.is_empty()).or(t.project).filter(|p| !p.is_empty())?;
        std::path::Path::new(&folder).join(rel)
    };
    Some(Payload::File { from: thread, path })
}

/// The right-click menu of a chip: Send to and the people and Pilots it can go to.
pub fn open_at(what: Payload, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App) {
    let rows = entries(what.clone(), what.from(), cx);
    nova_kit::overlays::context::open_at("send-to-menu", at, MENU_W, rows, window, cx);
}
