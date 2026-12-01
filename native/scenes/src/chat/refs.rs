//! Inline references (owner, Nov 5 2026: attaching a tool, a skill or a file links into the message the old app's way,
//! never a bubble on top of the composer). The draft holds the old app's tokens where the cursor was (`[[Research]]`, a
//! tool; `[[/web-research]]`, a skill; `[[+plan.pdf]]`, a file); the send keeps them as `[[icon:Name]]` (the old app's
//! shown form, `refs.ts toWire`), and the message draws each as a small inline chip in the text that opens the thing:
//! a tool its setup, a skill the skills page, a file the file. An agent reads them as plain words (core `plain_refs`).

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{div, prelude::FluentBuilder, px, AnyElement, App, Entity, Global, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window};
use nova_data::sequence_core::groupchat::{line_pieces, LinePiece};
use nova_kit::controls::composer::{Attachment, Composer};
use nova_kit::controls::text_area::{Atom, AtomTone, TextAreaEvent};
use nova_kit::controls::{fade_listener, hover_mix, hover_state, mix};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_1};

use super::data::Span;
use super::items::{open_link, Link};
use super::tools::TOOLS;
use super::view::ThreadView;

/// What an inline reference is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefKind {
    Tool,
    Skill,
    File,
    Setting,
    Lane,
    Other,
}

/// A Settings page or control that `@` can tag and agents can link inline (`[[setting:Name]]`).
#[derive(Clone, Copy, Debug)]
pub struct SettingTag {
    pub label: &'static str,
    pub slug: &'static str,
    pub icon: &'static str,
    pub detail: &'static str,
    pub key: &'static str,
}

/// Actionable Settings controls reachable from `@` or `[[setting:...]]` (Settings pages are read dynamically from `pages::settings::GROUPS`).
pub const SETTING_TAGS: &[SettingTag] = &[
    SettingTag { label: "Permission", slug: "privacy", icon: "shield", detail: "Security, approval", key: "permission" },
    SettingTag { label: "Browser", slug: "tools", icon: "globe", detail: "Tools, approval", key: "tools_enabled" },
    SettingTag { label: "Computer", slug: "tools", icon: "monitor", detail: "Tools, approval", key: "tools_enabled" },
    SettingTag { label: "Sandbox", slug: "devices", icon: "laptop", detail: "Devices, approval", key: "sandbox" },
    SettingTag { label: "Daily spend limit", slug: "usage", icon: "bar-chart", detail: "Usage, approval", key: "daily_spend_limit" },
    SettingTag { label: "Theme", slug: "appearance", icon: "sun", detail: "Appearance", key: "theme" },
    SettingTag { label: "Accent", slug: "appearance", icon: "sun", detail: "Appearance", key: "accent" },
    SettingTag { label: "Default model", slug: "providers", icon: "key", detail: "Providers", key: "default_model" },
    SettingTag { label: "Default Pilot", slug: "pilots", icon: "pilots", detail: "Pilots", key: "default_pilot" },
];

/// Looks up a Settings control or page by label, slug, or underlying setting key (case-insensitive), returning `(slug, icon)`.
pub fn setting_target(name: &str) -> Option<(&'static str, &'static str)> {
    let q = name.trim();
    if let Some(t) = SETTING_TAGS.iter().find(|t| {
        t.label.eq_ignore_ascii_case(q)
            || (!t.key.is_empty() && t.key.eq_ignore_ascii_case(q))
    }) {
        return Some((t.slug, t.icon));
    }
    crate::pages::settings::GROUPS
        .iter()
        .flat_map(|(_, rows)| rows.iter())
        .find(|(slug, _, _, label)| label.eq_ignore_ascii_case(q) || slug.eq_ignore_ascii_case(q))
        .map(|(slug, icon, _, _)| (*slug, *icon))
}

/// The Settings page slug a `[[setting:...]]` chip opens (defaults to `"general"`).
pub fn setting_slug(name: &str) -> &'static str {
    setting_target(name).map_or("general", |(slug, _)| slug)
}

/// Splits a `[[lane:...]]` payload into `(optional thread key, display title)`.
pub fn lane_parts(name: &str) -> (Option<&str>, &str) {
    match name.split_once('|') {
        Some((k, title)) if !k.trim().is_empty() && !title.trim().is_empty() => (Some(k.trim()), title.trim()),
        _ => (None, name.trim()),
    }
}

/// What a chip shows as its visible label (strips the thread key prefix on `[[lane:t12|Title]]`).
pub fn display_name<'a>(icon: &str, name: &'a str) -> &'a str {
    match kind_of(icon, name) {
        RefKind::Lane => lane_parts(name).1,
        _ => name,
    }
}

/// A reference's kind by its icon (the old app's icons too: `wand` a skill, `workflow` and `cc` its tools).
pub fn kind_of(icon: &str, name: &str) -> RefKind {
    match icon {
        "file" => RefKind::File,
        "sparkle" | "wand" => RefKind::Skill,
        "setting" => RefKind::Setting,
        "lane" => RefKind::Lane,
        _ if TOOLS.iter().any(|t| t.name == name) => RefKind::Tool,
        _ => RefKind::Other,
    }
}

/// The theme token a reference's chip is tinted with (T13): a skill violet, a command (a tool) blue, any other slash
/// entry teal, a file grey.
pub fn tone_of(kind: RefKind) -> AtomTone {
    match kind {
        RefKind::File => AtomTone::File,
        RefKind::Skill => AtomTone::Skill,
        RefKind::Tool | RefKind::Lane => AtomTone::Command,
        RefKind::Setting | RefKind::Other => AtomTone::Slash,
    }
}

/// The glyph a reference draws with.
pub fn glyph(icon: &str, name: &str) -> &'static str {
    match kind_of(icon, name) {
        RefKind::File => super::products::kind_of(name).map_or("paperclip", |k| k.0),
        RefKind::Skill => "sparkle",
        RefKind::Tool => TOOLS.iter().find(|t| t.name == name).map_or(nova_kit::icons::TOOLS_ICON, |t| t.icon),
        RefKind::Setting => setting_target(name).map_or("sliders", |(_, icon)| icon),
        RefKind::Lane => "git-branch",
        // R10l: a workspace command (`[[code:/ship]]`) wears the code glyph, like its row in the "+" list.
        RefKind::Other if icon == "code" => "code",
        RefKind::Other => "link",
    }
}

/// The draft token a picked tool, skill, file, setting or lane puts at the cursor.
pub fn tool_token(name: &str) -> String {
    format!("[[{name}]]")
}
pub fn skill_token(name: &str) -> String {
    format!("[[/{name}]]")
}
/// R10l (review 10, Nov 20 2026: "commands, tools, skills ... inline in the chat box and the chat"): a workspace command
/// picked from the "+" list goes in as its chip too; the send keeps it as `[[code:/name]]`, which an agent reads as
/// `/name` (core `plain_refs`), the slash command it runs.
pub fn command_token(name: &str) -> String {
    format!("[[>{}]]", name.trim_start_matches('/').replace(['[', ']', '\n'], "_"))
}
pub fn file_token(name: &str) -> String {
    format!("[[+{}]]", name.replace(['[', ']', '\n'], "_"))
}
pub fn setting_token(name: &str) -> String {
    format!("[[setting:{}]]", name.replace(['[', ']', '\n'], " ").trim())
}
pub fn lane_token(key: &str, title: &str) -> String {
    let clean = title.replace(['[', ']', '\n', '|'], " ");
    format!("[[lane:{key}|{}]]", clean.trim())
}

/// The draft as the chat keeps it: each draft token becomes its `[[icon:Name]]`; anything else stays as typed.
pub fn shown(draft: &str) -> String {
    let mut out = String::new();
    let mut rest = draft;
    while let Some(at) = rest.find("[[") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let inner = after.find("]]").map(|e| &after[..e]).filter(|i| !i.contains('\n'));
        let chip = inner.and_then(|i| {
            if let Some(s) = i.strip_prefix('/') {
                return (!s.is_empty()).then(|| format!("[[sparkle:{s}]]"));
            }
            if let Some(f) = i.strip_prefix('+') {
                return (!f.is_empty()).then(|| format!("[[file:{f}]]"));
            }
            if let Some(c) = i.strip_prefix('>') {
                return (!c.is_empty()).then(|| format!("[[code:/{c}]]"));
            }
            if let Some(s) = i.strip_prefix("setting:") {
                return (!s.trim().is_empty()).then(|| format!("[[setting:{}]]", s.trim()));
            }
            if let Some(l) = i.strip_prefix("lane:") {
                return (!l.trim().is_empty()).then(|| format!("[[lane:{}]]", l.trim()));
            }
            TOOLS.iter().find(|t| t.name == i).map(|t| format!("[[{}:{}]]", t.icon, t.name))
        });
        match (inner, chip) {
            (Some(i), Some(c)) => {
                out.push_str(&c);
                rest = &after[i.len() + 2..];
            }
            _ => {
                out.push_str("[[");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The files a person attached from the "+" menu, by the name their token carries (the path rides with the send).
#[derive(Default)]
pub struct Attached(pub HashMap<String, PathBuf>);
impl Global for Attached {}

/// What a send carries: the text as the chat keeps it (an attachment the composer still holds as a chip goes inline at
/// the end, the old app's `withFileChips`), and the paths of the files it names.
pub fn outgoing(text: &str, attachments: &[Attachment], cx: &App) -> (String, Vec<PathBuf>) {
    let mut shown = shown(text);
    let mut files = Vec::new();
    for p in line_pieces(&shown) {
        if let LinePiece::Ref { icon, name } = p {
            if icon == "file" {
                if let Some(path) = cx.try_global::<Attached>().and_then(|a| a.0.get(&name)) {
                    files.push(path.clone());
                }
            }
        }
    }
    for a in attachments {
        let token = format!("[[file:{}]]", a.name.replace(['[', ']', '\n'], "_"));
        if !shown.contains(&token) {
            shown = format!("{} {token}", shown.trim_end());
        }
        if let Some(p) = &a.path {
            if !files.contains(p) {
                files.push(p.clone());
            }
        }
    }
    (shown.trim().to_string(), files)
}

/// The references a draft holds, in order: each draft token's byte range and its kept `[[icon:Name]]` parts.
pub fn draft_refs(draft: &str) -> Vec<(std::ops::Range<usize>, String, String)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = draft[from..].find("[[").map(|a| from + a) {
        let Some(end) = draft[at..].find("]]").map(|e| at + e + 2) else { break };
        let token = &draft[at..end];
        let parsed = if !token[2..].contains("[[") { line_pieces(&shown(token)) } else { Default::default() };
        match parsed.as_slice() {
            [LinePiece::Ref { icon, name }] => {
                out.push((at..end, icon.clone(), name.clone()));
                from = end;
            }
            _ => from = at + 2,
        }
    }
    out
}

/// The composer's field draws each draft reference as its chip inside the text (the kit text area's atoms: one
/// character for the caret, Backspace and copy; the draft keeps the token, so the send is unchanged), and a dropped or
/// pasted file goes in as its reference.
pub fn install(composer: &Entity<Composer>, cx: &mut App) {
    let area = composer.read(cx).area.clone();
    area.update(cx, |a, cx| {
        a.set_atoms(Some(Rc::new(atom)), cx);
        a.set_paths(Some(Rc::new(|paths: &[PathBuf], cx: &mut App| paths.iter().filter_map(|p| attach_path(p, cx)).collect::<Vec<_>>().join(" "))));
    });
    // Scene renders (102j, 102k): once the staged draft is in, the caret after its chip, or the chip selected.
    if let Some(stage) = DRAFT_STAGE.with(|s| s.take()) {
        let mut pending = Some(stage);
        cx.subscribe(&area, move |area, ev: &TextAreaEvent, cx| {
            let first = area.read(cx).atoms().first().map(|(r, _)| r.clone());
            let (Some(r), true) = (first, *ev == TextAreaEvent::Changed) else { return };
            match pending.take() {
                Some(DraftStage::Caret) => area.update(cx, |a, cx| a.stage(r.end..r.end, true, cx)),
                Some(DraftStage::Selected) => area.update(cx, |a, cx| a.stage(r, true, cx)),
                None => {}
            }
        })
        .detach();
    }
}

/// A draft token as its chip: the reference's glyph and name, with an x that takes it out.
pub fn atom(token: &str) -> Option<Atom> {
    match draft_refs(token).as_slice() {
        [(r, icon, name)] if *r == (0..token.len()) => Some(Atom { icon: glyph(icon, name), label: display_name(icon, name).to_string().into(), tone: tone_of(kind_of(icon, name)), removable: true }),
        _ => None,
    }
}

/// Which draft state a scene shows in the composer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftStage {
    Caret,
    Selected,
}

thread_local! {
    static DRAFT_STAGE: Cell<Option<DraftStage>> = const { Cell::new(None) };
}

/// Stages the next composer's draft state (scene renders only; the next `install` takes it).
pub fn stage_draft(s: DraftStage) {
    DRAFT_STAGE.with(|c| c.set(Some(s)));
}

thread_local! {
    /// The mention catalogue and "@…" query a scene stages for the next composer (picker scenes, 372).
    static MENTIONS_STAGE: std::cell::RefCell<Option<(Vec<nova_kit::controls::composer::Mention>, &'static str)>> = const { std::cell::RefCell::new(None) };
}

/// The next composer's mention catalogue and the "@…" text that opens its picker (scene renders only;
/// it stays set for the process — a scene's passes re-apply it).
pub fn stage_mentions(list: Vec<nova_kit::controls::composer::Mention>, query: &'static str) {
    MENTIONS_STAGE.with(|c| *c.borrow_mut() = Some((list, query)));
    nova_kit::controls::composer::inline_menus();
}

/// The staged mention catalogue and query, when a scene set them.
pub fn staged_mentions() -> Option<(Vec<nova_kit::controls::composer::Mention>, &'static str)> {
    MENTIONS_STAGE.with(|c| c.borrow().clone())
}

/// The picker scene's catalogue (m01): two bots and a person all on the "Riley" handle — the bots'
/// rows chip provider and owner — so the draw shows a pick that is never a guess.
pub fn mention_picker_fixture() -> Vec<nova_kit::controls::composer::Mention> {
    use nova_kit::controls::composer::{Face, Mention};
    use nova_kit::icons::Mark;
    vec![
        Mention { name: "Riley".into(), hint: "Pilot".into(), face: Face::Mark(Mark::Shipper), provider: "claude".into(), owner: "Ana".into(), detail: "".into(), insert: None },
        Mention { name: "Riley".into(), hint: "Pilot".into(), face: Face::Mark(Mark::Scout), provider: "codex".into(), owner: "Bo".into(), detail: "".into(), insert: None },
        Mention { name: "Riley".into(), hint: "Design".into(), face: Face::Person { initials: "RP".into(), fill: crate::people::fill("Riley") }, provider: "".into(), owner: "".into(), detail: "".into(), insert: None },
    ]
}

/// The @ list's plugin rows (Grok Bot's picker): each installed connector with its brand logo (a plug when it has
/// none), a quiet state word and the kind; a pick puts its tool chip in the draft.
pub fn plugin_mentions(connectors: &[nova_data::sequence_core::connectors::Connector]) -> Vec<nova_kit::controls::composer::Mention> {
    use nova_kit::controls::composer::{Face, Mention};
    connectors
        .iter()
        .map(|c| {
            let state = match (&c.last_error, c.checked_at) {
                (Some(_), _) => "needs attention",
                (None, Some(_)) => "connected",
                (None, None) => "not checked",
            };
            Mention {
                name: c.name.clone().into(),
                hint: "Plugin".into(),
                face: Face::Icon(nova_kit::logos::key(&c.name).unwrap_or("plug")),
                provider: "".into(),
                owner: "".into(),
                detail: state.into(),
                insert: Some(tool_token(&c.name).into()),
            }
        })
        .collect()
}

/// An @ list routine row: a clock, the routine's name, when it runs, and the kind. A pick writes `@name`.
pub fn routine_mention(name: &str, when: &str) -> nova_kit::controls::composer::Mention {
    use nova_kit::controls::composer::{Face, Mention};
    Mention { name: name.to_string().into(), hint: "Routine".into(), face: Face::Icon("clock"), provider: "".into(), owner: "".into(), detail: when.to_string().into(), insert: None }
}

/// The `@` list's Settings rows: each Settings control and page with its icon and section; a pick inserts `[[setting:Name]]`.
pub fn setting_mentions() -> Vec<nova_kit::controls::composer::Mention> {
    use nova_kit::controls::composer::{Face, Mention};
    let controls = SETTING_TAGS.iter().map(|t| Mention {
        name: t.label.into(),
        hint: "Setting".into(),
        face: Face::Icon(t.icon),
        provider: "".into(),
        owner: "".into(),
        detail: t.detail.into(),
        insert: Some(setting_token(t.label).into()),
    });
    let pages = crate::pages::settings::GROUPS
        .iter()
        .flat_map(|(group, rows)| rows.iter().map(move |(_, icon, _, label)| (*group, *icon, *label)))
        .map(|(group, icon, label)| Mention {
            name: label.into(),
            hint: "Setting".into(),
            face: Face::Icon(icon),
            provider: "".into(),
            owner: "".into(),
            detail: group.into(),
            insert: Some(setting_token(label).into()),
        });
    controls.chain(pages).collect()
}

/// The `@` list's Session rows (walk r5, owner Nov 29, 11.png: "calling actual sessions"): each top-level thread by
/// its title, its state or its project's folder as the quiet words beside it; a pick writes its chip
/// (`[[lane:tID|Title]]`), which opens the thread. A channel is not a session.
pub fn session_mentions(threads: &[nova_data::sequence_core::store::Thread]) -> Vec<nova_kit::controls::composer::Mention> {
    use nova_kit::controls::composer::{Face, Mention};
    threads
        .iter()
        .filter(|t| t.kind == "chat" && !t.title.trim().is_empty())
        .map(|t| {
            let title = t.title.trim();
            let folder = t.project.as_deref().map(|p| p.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(p).to_string());
            let detail = match t.status.as_str() {
                "running" => Some("Working".to_string()),
                "waiting" => Some("Needs you".to_string()),
                "failed" => Some("Failed".to_string()),
                _ => folder,
            };
            Mention {
                name: title.to_string().into(),
                hint: "Session".into(),
                face: Face::Icon("git-branch"),
                provider: "".into(),
                owner: "".into(),
                detail: detail.unwrap_or_default().into(),
                insert: Some(lane_token(&crate::real::thread_key(t.id), title).into()),
            }
        })
        .collect()
}

/// The mixed picker scene's catalogue (m02): Pilots, a person, two routines and two plugins, as one @ list.
pub fn mention_picker_mixed_fixture() -> Vec<nova_kit::controls::composer::Mention> {
    use nova_kit::controls::composer::{Face, Mention};
    use nova_kit::icons::Mark;
    let bot = |name: &str, mark: Mark, provider: &str| Mention { name: name.to_string().into(), hint: "Pilot".into(), face: Face::Mark(mark), provider: provider.into(), owner: "".into(), detail: "".into(), insert: None };
    let session = |name: &str, detail: &str| Mention { name: name.to_string().into(), hint: "Session".into(), face: Face::Icon("git-branch"), provider: "".into(), owner: "".into(), detail: detail.to_string().into(), insert: Some(lane_token("t7", name).into()) };
    let plugin = |name: &str, state: &str| Mention { name: name.to_string().into(), hint: "Plugin".into(), face: Face::Icon("plug"), provider: "".into(), owner: "".into(), detail: state.to_string().into(), insert: Some(tool_token(name).into()) };
    vec![
        bot("Lead", Mark::Lead, "claude"),
        bot("Scout", Mark::Scout, "codex"),
        bot("Shipper", Mark::Shipper, "claude"),
        session("Signup form", "Working"),
        session("Launch page copy", "site"),
        routine_mention("Weekly launch digest", "Every Friday at 9:00"),
        routine_mention("Staging link check", "Every 2 hours"),
        plugin("Tracker", "connected"),
        plugin("Issue sync", "needs attention"),
    ]
}

/// A picked, dropped or pasted file: kept by name for the send; its draft token.
fn attach_path(p: &Path, cx: &mut App) -> Option<String> {
    let name = p.file_name()?.to_string_lossy().to_string();
    cx.default_global::<Attached>().0.insert(name.replace(['[', ']', '\n'], "_"), p.to_path_buf());
    Some(file_token(&name))
}

/// "+ Attach file": the native dialog; each picked file goes in at the cursor as its inline token (never a chip strip).
pub fn attach_inline(composer: WeakEntity<Composer>, cx: &mut App) {
    let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = rx.await else { return };
        cx.update(|cx| {
            for p in paths {
                let Some(token) = attach_path(&p, cx) else { continue };
                if let Some(c) = composer.upgrade() {
                    insert_plain(&c, &token, cx);
                }
            }
        });
    })
    .detach();
}

/// `text` at the composer's cursor as its own word (no focus change: the dialog had it).
pub fn insert_plain(composer: &Entity<Composer>, text: &str, cx: &mut App) {
    composer.update(cx, |c, cx| {
        let (before, at) = {
            let a = c.area.read(cx);
            (a.text().to_string(), a.cursor())
        };
        let glue = before[..at.min(before.len())].chars().last().is_some_and(|ch| !ch.is_whitespace());
        let with = format!("{}{text} ", if glue { " " } else { "" });
        c.area.update(cx, |a, cx| a.insert(&with, cx));
        cx.notify();
    });
}

/// Where a tool, skill, setting or lane chip leads: Automation to Automations, the other tools to Settings > Tools,
/// a skill to Settings > Skills, a setting to its Settings page, a keyed lane to its thread. Files open through the
/// thread's link (`open`).
pub fn ref_route(kind: RefKind, name: &str) -> Option<nova_shell::Route> {
    use nova_shell::Route;
    match kind {
        RefKind::Tool if name == "Routine" || name == "Automation" => Some(Route::Automations),
        RefKind::Tool => Some(Route::SettingsPage("tools".into())),
        RefKind::Skill => Some(Route::Page("skills".into())),
        RefKind::Setting => Some(Route::SettingsPage(setting_slug(name).into())),
        RefKind::Lane => lane_parts(name).0.map(|k| Route::Channel(k.into())),
        RefKind::File | RefKind::Other => None,
    }
}

/// A message's attached files ("Attached file: <path>" lines the send adds for the agent): the text without them, and
/// the paths.
pub fn attached(text: &str) -> (String, Vec<PathBuf>) {
    let mut paths = Vec::new();
    // Review 15 #6: the retired harness wrote "Attached files, read them with your tools:" and then `@<path>` (on the
    // line or one a line). That instruction is for the agent only; the message shows each file as its chip.
    let mut listed: Vec<PathBuf> = Vec::new();
    let mut in_list = false;
    let mut kept: Vec<&str> = Vec::new();
    for l in text.lines() {
        let line = l.trim();
        if let Some(p) = line.strip_prefix("Attached file: ") {
            paths.push(PathBuf::from(p.trim()));
            in_list = false;
            continue;
        }
        if let Some(rest) = line.strip_prefix(ATTACHED_HEADER) {
            in_list = true;
            listed.extend(rest.split(" @").map(|p| p.trim().trim_start_matches('@').trim()).filter(|p| !p.is_empty()).map(PathBuf::from));
            continue;
        }
        if in_list {
            if let Some(p) = line.strip_prefix('@') {
                listed.push(PathBuf::from(p.trim()));
                continue;
            }
            if line.is_empty() {
                continue;
            }
            in_list = false;
        }
        kept.push(l);
    }
    let mut out = kept.join("\n").trim_end().to_string();
    for p in listed {
        let name = base_name(&p);
        let token = format!("[[file:{name}]]");
        if !out.contains(&token) {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&token);
        }
        paths.push(p);
    }
    (out, paths)
}

/// A path's last part, split at either slash: a Windows path read on a Mac keeps its backslashes.
fn base_name(p: &std::path::Path) -> String {
    let whole = p.to_string_lossy();
    whole.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or(&whole).to_string()
}

/// The attached path a chip names.
fn file_for(files: &[PathBuf], name: &str) -> Option<PathBuf> {
    files.iter().find(|p| base_name(p) == name).cloned()
}

/// The retired harness's attachment line, which a chat written then still carries.
const ATTACHED_HEADER: &str = "Attached files, read them with your tools:";

/// A text run of an inline line, its attachment lines dropped: the space it ends on stays, so a mention after it ("Can
/// @Scout") keeps its gap now that a sent mention is plain words. A run that is only a space ("@Lead @Shipper") keeps
/// it too, so two mentions never touch.
pub fn run_text(text: &str) -> String {
    let (mut kept, _) = attached(text);
    if text.ends_with(' ') && !kept.ends_with(' ') {
        kept.push(' ');
    }
    kept
}
/// Whether a message carries inline references (it draws as words and chips, not Markdown).

/// Whether a body is one plain paragraph that names someone: it draws through `flow`, so each mention is its chip
/// (a body with Markdown keeps the document renderer).
/// A paragraph with a reference and no Markdown, drawn by `flow`.
pub fn inline_plain(spans: &[Span]) -> bool {
    let linked = has_refs(spans) || spans.iter().any(|s| matches!(s, Span::Mention { .. }));
    let plain = spans.iter().all(|s| match s {
        Span::Text(x) => !x.trim().contains('\n') && !x.contains('*') && !x.contains('`') && !x.contains('#') && !x.trim_start().starts_with("- "),
        Span::Mention { .. } => true,
    });
    linked && plain
}

pub fn inline_mention(spans: &[Span]) -> bool {
    let named = spans.iter().any(|s| matches!(s, Span::Mention { .. }));
    let plain = spans.iter().all(|s| match s {
        Span::Text(x) => !x.contains('\n') && !x.contains('*') && !x.contains('`') && !x.contains('#') && !x.trim_start().starts_with("- "),
        Span::Mention { .. } => true,
    });
    named && plain
}

/// A body's paragraphs, split at each blank line, with every mention kept in the paragraph that names it. A body
/// with Markdown and a mention draws paragraph by paragraph, so the plain ones still show the mention as its chip
/// (Good Company BRAND.md 16: never plain @text) and the rest keep the document renderer.
pub fn paragraphs(spans: &[Span]) -> Vec<Vec<Span>> {
    let mut out: Vec<Vec<Span>> = vec![Vec::new()];
    for s in spans {
        match s {
            Span::Mention { .. } => out.last_mut().expect("one paragraph").push(s.clone()),
            Span::Text(text) => {
                for (i, part) in text.split("\n\n").enumerate() {
                    if i > 0 {
                        out.push(Vec::new());
                    }
                    if !part.is_empty() {
                        out.last_mut().expect("one paragraph").push(Span::Text(part.to_string().into()));
                    }
                }
            }
        }
    }
    out.retain(|p| !p.is_empty());
    out
}

/// A paragraph's source text, a mention as "@name" (what the document renderer reads).
pub fn source(spans: &[Span]) -> String {
    spans.iter().map(|s| match s { Span::Text(x) => x.to_string(), Span::Mention { name, .. } => format!("@{name}") }).collect()
}

pub fn has_refs(spans: &[Span]) -> bool {
    spans.iter().any(|s| matches!(s, Span::Text(t) if line_pieces(&attached(t).0).iter().any(|p| matches!(p, LinePiece::Ref { .. }))))
}

/// The body as words and inline chips, wrapping like text (the old app's `Entities`): mentions keep their Pilot's
/// colour, each reference is a small chip that opens what it names.
pub fn flow(ix: usize, spans: &[Span], view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let all: String = spans.iter().map(|s| match s { Span::Text(x) => x.to_string(), Span::Mention { name, .. } => format!("@{name}") }).collect();
    let (_, files) = attached(&all);
    // Review 13 item 9: two or more files dropped at once draw as one attachment group under the words, never a
    // chip each in the line.
    let dropped = dropped_files(spans);
    let grouped = dropped.len() >= GROUP_AT;
    // The message role's size and line (14/20), so a body with chips or a Pilot mention reads like any other message.
    let row = div().flex().flex_wrap().items_center().text_size(u(nova_kit::typeface::Role::MESSAGE.size)).line_height(u(nova_kit::typeface::MESSAGE_LINE)).text_color(t.text1);
    let mut n = 0;
    let word = |w: &str| div().flex_none().whitespace_nowrap().child(w.to_string());
    // The row's pieces. A chip waits in `held` for the word after it: a comma or a full stop stays on the chip's line
    // instead of starting the next one alone.
    let mut pieces: Vec<AnyElement> = Vec::new();
    let mut held: Option<AnyElement> = None;
    for s in spans {
        match s {
            Span::Mention { name, .. } => {
                pieces.extend(held.take());
                held = Some(mention_chip(ix, name, &t).into_any_element());
            }
            Span::Text(text) => {
                let text = run_text(text);
                for p in line_pieces(&text) {
                    match p {
                        LinePiece::Text(words) => {
                            for (li, line) in words.split('\n').enumerate() {
                                if li > 0 {
                                    pieces.extend(held.take());
                                    pieces.push(div().w_full().h(px(0.)).into_any_element());
                                }
                                for w in line.split_inclusive(' ') {
                                    // A space keeps its width at the end of a word.
                                    let el = word(&w.replace(' ', "\u{00A0}"));
                                    match held.take() {
                                        Some(chip) if closes(w) => pieces.push(div().flex_none().flex().items_center().debug_selector(move || format!("ref-glued-{ix}")).child(chip).child(el).into_any_element()),
                                        chip => {
                                            pieces.extend(chip);
                                            pieces.push(el.into_any_element());
                                        }
                                    }
                                }
                            }
                        }
                        LinePiece::Ref { icon: i, .. } if grouped && kind_of(&i, "") == RefKind::File => {}
                        LinePiece::Ref { icon: i, name } => {
                            pieces.extend(held.take());
                            held = Some(chip(ix, n, &i, &name, &files, view, window, cx));
                            n += 1;
                        }
                    }
                }
            }
        }
    }
    pieces.extend(held);
    if !grouped {
        return row.children(pieces).into_any_element();
    }
    // The words keep their line; a body that is only files draws the group alone.
    let words = !pieces.is_empty() && !all_blank(spans);
    div()
        .flex()
        .flex_col()
        .gap(u(GROUP_GAP))
        .when(words, |d| d.child(row.children(pieces)))
        .child(file_group(ix, &dropped, &files, view, window, cx))
        .into_any_element()
}

/// Scenes 102f3 and 102f6 (review 13 item 9): Priya drops `n` files into the channel at once, with a line of words.
pub fn items_dropped(n: usize) -> Vec<super::data::Item> {
    use super::data::{t, Item, Who};
    const NAMES: [&str; 6] = ["launch-plan.pdf", "signup-copy.md", "checklist.xlsx", "hero-final.png", "faq.md", "press-kit.zip"];
    let files: String = NAMES.iter().take(n).map(|f| format!(" [[file:{f}]]")).collect();
    let priya = Who::Person { name: "Priya Shah".into(), initials: "PS".into(), fill: crate::people::fill("Priya Shah") };
    vec![
        Item::message(Who::me(), "10:40", vec![t("Can you send everything for the launch review?")]),
        Item::message(priya, "10:42", vec![t(&format!("Here is everything for the review.{files}"))]),
    ]
}

/// Scene `102gr`: a person calls a Pilot in by name, and its first reply is a shaped answer (review 15 #1 and #3): the
/// mention reads inline, and the reply is one name line and plain text.
pub fn items_guest_reply() -> Vec<super::data::Item> {
    use super::data::{t, Item, Span, Who};
    use nova_kit::icons::Mark;
    let ask = vec![t("Can "), Span::Mention { name: "Scout".into(), pilot: Some(Mark::Scout) }, t(" build the signup page and open the preview?")];
    let shaped = "The signup page is built and the preview is open.\nDid: wrote the page with the form and ran the checks.\n- src/signup.rs\n- `cargo test -p signup`\nNext: point the main site at it.";
    let mut reply = Item::message(Who::Pilot(Mark::Scout), "10:44", vec![t(shaped)]);
    if let Item::Message { joined, .. } = &mut reply {
        *joined = true;
    }
    vec![Item::message(Who::me(), "10:43", ask), reply]
}

/// From this many files in one message, they draw as one group (review 13 item 9).
pub const GROUP_AT: usize = 2;
/// Files the closed group shows before its "+N more" tile; the tile takes the last slot of two rows.
pub const GROUP_SHOWN: usize = 4;
/// A file in a chat is the kit's attachment card (Max, Nov 30 1842-04, replacing the 32 high grey chip): its height
/// and corner, two to a row in a group.
pub const FILE_TILE_H: f32 = nova_kit::controls::attachment::ATTACH_H;
pub(crate) const FILE_TILE_R: f32 = nova_kit::units::radius::BUBBLE;
pub(crate) const FILE_TILE_PAD: f32 = nova_kit::controls::attachment::ATTACH_PAD;
const GROUP_GAP: f32 = 8.0;
/// The group's width at most: two tiles of about 216 (the reading column is 680).
pub const GROUP_W: f32 = 440.0;

/// The files a body names, in order, each once.
pub fn dropped_files(spans: &[Span]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in spans {
        if let Span::Text(t) = s {
            for p in line_pieces(&attached(t).0) {
                if let LinePiece::Ref { icon: i, name } = p {
                    if kind_of(&i, &name) == RefKind::File && !out.contains(&name) {
                        out.push(name);
                    }
                }
            }
        }
    }
    out
}

/// Whether the body holds nothing but references and spaces.
fn all_blank(spans: &[Span]) -> bool {
    spans.iter().all(|s| match s {
        Span::Text(t) => line_pieces(&attached(t).0).iter().all(|p| match p {
            LinePiece::Text(w) => w.trim().is_empty(),
            LinePiece::Ref { .. } => true,
        }),
        Span::Mention { .. } => false,
    })
}

/// What the closed group draws: the files it shows, and how many wait behind "+N more" (none when all fit).
pub fn group_slots(count: usize, open: bool) -> (usize, usize) {
    if open || count <= GROUP_SHOWN {
        (count, 0)
    } else {
        (GROUP_SHOWN - 1, count - (GROUP_SHOWN - 1))
    }
}

/// Several files dropped at once (review 13 item 9): the count, then the files as grey tiles two to a row. Past four
/// the last tile reads "+N more" and opens the group to the whole list; the count then offers "Show less".
fn file_group(ix: usize, names: &[String], files: &[PathBuf], view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let key = gpui::ElementId::Name(format!("file-group-{}-{ix}", view.entity_id()).into());
    let open = window.use_keyed_state(key, cx, |_, _| false);
    let is_open = *open.read(cx);
    let (shown, more) = group_slots(names.len(), is_open);
    let toggle = |o: &Entity<bool>| {
        let o = o.clone();
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            o.update(cx, |v, cx| {
                *v = !*v;
                cx.notify();
            })
        }
    };
    let host = view.downgrade();
    let fill = super::items::dm_ink(&t).pilot;
    let mut tiles: Vec<AnyElement> = names
        .iter()
        .take(shown)
        .enumerate()
        .map(|(n, name)| {
            let path = file_for(files, name.as_str());
            let key = match &path {
                Some(p) => format!("file/{}", p.to_string_lossy().replace('\\', "/")),
                None => format!("file/{name}"),
            };
            let host = host.clone();
            let word = super::products::kind_of(name).map_or("File", |k| k.1);
            let a = nova_kit::controls::Attachment { glyph: glyph("file", name), name: name.clone().into(), meta: word.into(), thumb: None, grid: false };
            nova_kit::controls::attachment(format!("file-tile-{ix}-{n}"), &a, fill, window, cx)
                .flex_1()
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    open_link(Link::Chip(&key), &host, window, cx);
                })
                .into_any_element()
        })
        .collect();
    if more > 0 {
        let a = nova_kit::controls::Attachment { glyph: "plus", name: format!("{more} more").into(), meta: "".into(), thumb: None, grid: false };
        tiles.push(nova_kit::controls::attachment(format!("file-group-more-{ix}"), &a, fill, window, cx).flex_1().on_click(toggle(&open)).into_any_element());
    }
    let mut rows = div().flex().flex_col().gap(u(GROUP_GAP));
    let mut it = tiles.into_iter();
    while let Some(a) = it.next() {
        let b = it.next().unwrap_or_else(|| div().flex_1().px(u(FILE_TILE_PAD)).into_any_element());
        rows = rows.child(div().flex().gap(u(GROUP_GAP)).child(a).child(b));
    }
    let count = names.len();
    let head = div()
        .flex()
        .items_center()
        .gap(u(8.))
        .child(label(format!("{count} files"), Role::META, t.text3).debug_selector(move || format!("file-group-count-{ix}")))
        .when(is_open && count > GROUP_SHOWN, |d| {
            d.child(
                div()
                    .id(gpui::ElementId::Name(format!("file-group-less-{ix}").into()))
                    .debug_selector(move || format!("file-group-less-{ix}"))
                    .cursor_pointer()
                    .on_click(toggle(&open))
                    .child(label("Show less", Role::META, t.text2)),
            )
        });
    div()
        .debug_selector(move || format!("file-group-{ix}"))
        .w_full()
        .max_w(u(GROUP_W))
        .flex()
        .flex_col()
        .gap(u(6.))
        .child(head)
        .child(rows)
        .into_any_element()
}

/// Whether a word starts with punctuation that closes what came before it (", then"): it may not start a line.
fn closes(word: &str) -> bool {
    word.starts_with([',', '.', ';', ':', '!', '?', ')'])
}

/// A mention in a sent message (review 15, Nov 24 2026; BRAND.md 16 amended): the name inline at the text's own height,
/// in [`mention_ink`] at 600, with no pill and no face. The composer keeps its chip; a sent line reads as words.
pub fn mention_chip(ix: usize, name: &SharedString, t: &nova_kit::Theme) -> gpui::Div {
    let k = name.to_string();
    div()
        .flex_none()
        .whitespace_nowrap()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(mention_ink(t))
        .debug_selector(move || format!("mention-chip-{ix}-{k}"))
        .child(name.to_string())
}

/// A mention's name in the link colour (BRAND 2: deep sky for links, mentions and focus on light, sky on dark), as
/// Slack draws a mention in its link blue; the pill stays the selected grey (BRAND 16).
pub fn mention_ink(t: &nova_kit::Theme) -> gpui::Hsla {
    t.primary
}

/// A one-line label whose `[[icon:Name]]` references draw as small inline chips, never as their tokens (owner, Nov 5
/// 2026: the goal line, a step, a queued message): its words in `role` and `color`, each chip its glyph and name.
/// Drawn inert: the row it sits in does the rest. Text without references is a plain label.
pub fn inline_label(text: &str, role: Role, color: gpui::Hsla, cx: &App) -> AnyElement {
    let pieces = line_pieces(text);
    if !pieces.iter().any(|p| matches!(p, LinePiece::Ref { .. })) {
        return label(text.to_string(), role, color).into_any_element();
    }
    let t = cx.theme();
    let mut row = div().flex().items_center().min_w(px(0.)).overflow_hidden();
    for p in pieces {
        row = match p {
            // A space keeps its width at either end of the words.
            LinePiece::Text(w) => row.child(label(w.replace('\n', " ").replace(' ', "\u{00A0}"), role, color).flex_none()),
            LinePiece::Ref { icon: i, name } => {
                let shown_name = display_name(&i, &name).to_string();
                row.child(
                    chip_frame(role.size, gpui::transparent_black(), t.border_control)
                        .debug_selector({
                            let sel = format!("ref-chip-{shown_name}");
                            move || sel
                        })
                        .child(ref_glyph(&i, &name, t.text2))
                        .child(label(shown_name, role, color)),
                )
            }
        };
    }
    row.into_any_element()
}

/// A reference chip's glyph: a tool or skill wears its painted tile (owner, Nov 15 night: creative tool icons); a
/// file or anything else keeps its plain glyph in `ink`. One function for every chip, so a tool reads the same width
/// in a message, on a goal step and on a queued line.
pub fn ref_glyph(icon_name: &str, name: &str, ink: gpui::Hsla) -> AnyElement {
    match kind_of(icon_name, name) {
        RefKind::Tool | RefKind::Skill => nova_kit::icons::tool_tile(glyph(icon_name, name), CHIP_TILE).into_any_element(),
        _ => icon(glyph(icon_name, name), CHIP_ICON, ink).into_any_element(),
    }
}

/// A tool chip's painted tile: a touch bigger than the plain glyph so its paint reads.
pub const CHIP_TILE: f32 = 14.0;

/// One chip for every reference, a tool's, a skill's or a file's, in a message, on the goal line, a step or a queued
/// line (owner, 23:30Z: the tool chip and the file clip looked different): one text line thin, the draft's chip numbers
/// (the kit text area's atoms: 8 in, 5 between, a 12 glyph, a full pill, a hairline).
pub const CHIP_TEXT: f32 = 14.0;
pub const CHIP_ICON: f32 = 12.0;
/// 8, so the glyph clears the round cap of the pill (owner, Nov 19 review 5: the skills and tools in the chat are rounded).
pub const CHIP_PAD: f32 = 8.0;
pub const CHIP_GAP: f32 = 5.0;

/// A chip's height for its words' size: 22 for the message's 14 (the draft's chip in its 23 line), less for smaller words.
pub fn chip_height(text: f32) -> f32 {
    text + 8.0
}

/// The chip's frame (a row; the caller adds the glyph and the name).
pub(crate) fn chip_frame(text: f32, fill: gpui::Hsla, border: gpui::Hsla) -> gpui::Div {
    div()
        .flex_none()
        .mx(u(sp_1))
        .h(u(chip_height(text)))
        .px(u(CHIP_PAD))
        .flex()
        .items_center()
        .gap(u(CHIP_GAP))
        .rounded_full()
        .bg(fill)
        .border(nova_kit::units::hair(0.5))
        .border_color(border)
}

#[allow(clippy::too_many_arguments)]
fn chip(ix: usize, n: usize, icon_name: &str, name: &str, files: &[PathBuf], view: &Entity<ThreadView>, window: &mut Window, cx: &mut App) -> AnyElement {
    let t = cx.theme().clone();
    let id = gpui::ElementId::Name(format!("ref-{ix}-{n}").into());
    let hs = hover_state(id.clone(), window, cx);
    let h = hover_mix(&hs, window, cx);
    let kind = kind_of(icon_name, name);
    let host = view.downgrade();
    let (name_s, path) = (name.to_string(), file_for(files, name));
    let shown_name = display_name(icon_name, name).to_string();
    let sel = format!(
        "ref-{ix}-{n}-{}",
        match kind {
            RefKind::Tool => "tool",
            RefKind::Skill => "skill",
            RefKind::File => "file",
            RefKind::Setting => "setting",
            RefKind::Lane => "lane",
            RefKind::Other => "other",
        }
    );
    chip_frame(CHIP_TEXT, mix(gpui::transparent_black(), t.hover, h), mix(t.border_control, t.border_strong, h))
        .id(id)
        .debug_selector(move || sel)
        .cursor_pointer()
        .on_hover(fade_listener(hs))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            match ref_route(kind, &name_s) {
                Some(r) => nova_shell::navigate(r, window, cx),
                None if kind == RefKind::Lane => {
                    let want = lane_parts(&name_s).1;
                    if let Some(api) = nova_data::api(cx) {
                        if let Some(t) = crate::real::listed(&api).into_iter().find(|t| t.title.trim().eq_ignore_ascii_case(want)) {
                            nova_shell::navigate(nova_shell::Route::Channel(crate::real::thread_key(t.id).into()), window, cx);
                        }
                    }
                }
                None => {
                    let key = match &path {
                        Some(p) => format!("file/{}", p.to_string_lossy().replace('\\', "/")),
                        None => format!("file/{name_s}"),
                    };
                    open_link(Link::Chip(&key), &host, window, cx);
                }
            }
        })
        .child(ref_glyph(icon_name, name, mix(t.text2, t.text1, h)))
        .child(div().text_size(u(CHIP_TEXT)).line_height(u(20.)).child(SharedString::from(shown_name)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review 15: a sent mention is plain words, so the space before it is the run's own: an inline run keeps the space
    /// it ends on (attachment lines still go); a run of only spaces or attachments stays empty.
    #[test]
    fn a_run_keeps_the_space_before_a_mention() {
        assert_eq!(run_text("Can "), "Can ");
        assert_eq!(run_text("Can"), "Can");
        assert_eq!(run_text("see this\nAttached file: /tmp/a.png"), "see this");
        assert_eq!(run_text("Attached file: /tmp/a.png"), "");
    }

    fn open_channel(moment: super::super::Moment, cx: &mut gpui::TestAppContext) -> &mut gpui::VisualTestContext {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        super::super::stage(moment);
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Channel("site-launch".into()), nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        vcx
    }

    fn tiles(vcx: &mut gpui::VisualTestContext, ix: usize) -> usize {
        (0..12).filter(|n| vcx.debug_bounds(Box::leak(format!("file-tile-{ix}-{n}").into_boxed_str())).is_some()).count()
    }

    /// Review 13 item 9: several documents dropped at once are one attachment group with a count, never a
    /// card or chip each. Three draw whole; six draw three and "+3 more", which opens to all six and "Show less" closes.
    /// Tiles are the kit's attachment card (since Nov 30, half the group's width as before), two to a row; no file of the
    /// group is also a chip in the line.
    #[gpui::test]
    fn several_dropped_files_draw_as_one_group_that_opens_to_the_list(cx: &mut gpui::TestAppContext) {
        use super::super::Moment;
        for (moment, n) in [(Moment::Files102f3, 3usize), (Moment::Files102f6, 6)] {
            let vcx = open_channel(moment, cx);
            let ix = (0..6).find(|i| vcx.debug_bounds(Box::leak(format!("file-group-{i}").into_boxed_str())).is_some()).unwrap_or_else(|| panic!("{n} files: one group draws"));
            assert!((0..6).filter(|i| vcx.debug_bounds(Box::leak(format!("file-group-{i}").into_boxed_str())).is_some()).count() == 1, "{n} files: exactly one group");
            assert!((0..8).all(|k| vcx.debug_bounds(Box::leak(format!("ref-{ix}-{k}-file").into_boxed_str())).is_none()), "{n} files: no file is also an inline chip");
            assert!(vcx.debug_bounds(Box::leak(format!("file-group-count-{ix}").into_boxed_str())).is_some(), "{n} files: the group says how many");
            let (a, b) = (vcx.debug_bounds(Box::leak(format!("file-tile-{ix}-0").into_boxed_str())).unwrap(), vcx.debug_bounds(Box::leak(format!("file-tile-{ix}-1").into_boxed_str())).unwrap());
            // Contract change (Max, Nov 30 18:42, 1842-04: "I hate how this attached looks"): each file is the kit's
            // attachment card, its height, each still half the group's row.
            assert!((f32::from(a.size.height) - FILE_TILE_H).abs() < 0.5 && a.origin.y == b.origin.y && a.right() <= b.left(), "{n} files: attachment cards, two to a row: {a:?} {b:?}");
            let group = vcx.debug_bounds(Box::leak(format!("file-group-{ix}").into_boxed_str())).unwrap();
            assert!((f32::from(a.size.width + b.size.width) + GROUP_GAP - f32::from(group.size.width)).abs() < 1.0, "{n} files: the two tiles fill the group's row: {a:?} {b:?} in {group:?}");
            let more = Box::leak(format!("file-group-more-{ix}").into_boxed_str());
            if n <= GROUP_SHOWN {
                assert_eq!(tiles(vcx, ix), n, "{n} files: every file shows");
                let c = vcx.debug_bounds(Box::leak(format!("file-tile-{ix}-2").into_boxed_str())).unwrap();
                assert!((f32::from(c.size.width) - f32::from(a.size.width)).abs() < 0.5, "{n} files: a lone tile keeps half the row: {c:?} vs {a:?}");
                assert!(vcx.debug_bounds(more).is_none(), "{n} files: nothing waits behind more");
                continue;
            }
            assert_eq!(tiles(vcx, ix), GROUP_SHOWN - 1, "{n} files: the closed group shows three");
            let m = vcx.debug_bounds(more).expect("the +N more tile");
            vcx.simulate_click(m.center(), gpui::Modifiers::none());
            vcx.run_until_parked();
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            assert_eq!(tiles(vcx, ix), n, "{n} files: open, the group lists every file");
            let less = vcx.debug_bounds(Box::leak(format!("file-group-less-{ix}").into_boxed_str())).expect("Show less");
            vcx.simulate_click(less.center(), gpui::Modifiers::none());
            vcx.run_until_parked();
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            assert_eq!(tiles(vcx, ix), GROUP_SHOWN - 1, "{n} files: Show less closes it");
        }
    }

    /// The group's control: one file stays a chip in the line, no group.
    #[test]
    fn one_file_is_no_group() {
        assert_eq!(dropped_files(&[super::super::data::t("See [[file:a.pdf]] and [[file:a.pdf]]")]).len(), 1);
        assert_eq!(group_slots(1, false), (1, 0));
        assert_eq!(group_slots(4, false), (4, 0));
        assert_eq!(group_slots(6, false), (3, 3));
        assert_eq!(group_slots(6, true), (6, 0));
        assert!(GROUP_AT == 2);
    }

    /// Good Company BRAND.md 16: a mention is never plain @text. A body with Markdown splits at blank lines, the
    /// mention stays in its own paragraph, and that paragraph alone is the one drawn as words and chips.
    #[test]
    fn a_markdown_body_keeps_each_mention_in_its_paragraph() {
        use super::super::data::{at, t};
        let body = [t("Two things:\n\n- one\n- two\n\nOver to "), at("Shipper", None), t(" for the tests.")];
        assert!(!inline_mention(&body), "control: the whole body has a list, so it is not one plain paragraph");
        let pars = paragraphs(&body);
        assert_eq!(pars.len(), 3, "{pars:?}");
        assert_eq!((inline_mention(&pars[0]), inline_mention(&pars[1]), inline_mention(&pars[2])), (false, false, true));
        assert_eq!(source(&pars[2]), "Over to @Shipper for the tests.");
        assert_eq!(source(&pars[1]), "- one\n- two", "the list keeps its Markdown");
        assert_eq!(paragraphs(&[t("one line")]).len(), 1);
        assert!(paragraphs(&[t("\n\n")]).is_empty(), "blank lines alone make no paragraph");
    }

    /// T13 (owner walkthrough, Nov 6: "I like the tags in chat; add some colour"): a skill, a command and a slash entry
    /// each draw a different theme token, a file stays grey, in both themes.
    #[test]
    fn skill_command_and_slash_chips_use_three_different_tokens() {
        for t in [nova_kit::theme::Theme::light(), nova_kit::theme::Theme::dark()] {
            let ink = |k| tone_of(k).ink(&t);
            let (skill, command, slash) = (ink(RefKind::Skill), ink(RefKind::Tool), ink(RefKind::Other));
            assert!(skill.is_some() && command.is_some() && slash.is_some());
            assert!(skill != command && command != slash && skill != slash, "{skill:?} {command:?} {slash:?}");
            assert_eq!(ink(RefKind::File), None, "a file stays the grey chip");
        }
        assert_eq!(atom("[[/code-review]]").map(|a| a.tone), Some(AtomTone::Skill));
    }

    /// R10l: a workspace command picked from the "+" list is a chip in the box (the code glyph, its name) and in the sent
    /// message, and the agent reads it as the slash command.
    #[test]
    fn a_picked_command_is_a_chip_in_the_box_and_the_message() {
        let token = command_token("/review-pr");
        assert_eq!(token, "[[>review-pr]]");
        let a = atom(&token).expect("the box draws it as a chip");
        assert_eq!((a.icon, a.label.as_ref(), a.tone), ("code", "/review-pr", AtomTone::Slash));
        let sent = shown(&format!("{token} then merge"));
        assert_eq!(sent, "[[code:/review-pr]] then merge");
        assert!(matches!(line_pieces(&sent).first(), Some(LinePiece::Ref { icon, name }) if icon == "code" && name == "/review-pr"), "the message draws its chip");
        assert_eq!(nova_data::sequence_core::groupchat::plain_refs(&sent), "/review-pr then merge", "the agent gets the command");
        let listed = super::super::tools::slash_list(&[], &[("ship".into(), "Run the checks, then push".into())], super::super::tools::chat_commands());
        let ship = listed.iter().find(|c| c.name.as_ref() == "/ship").expect("the workspace command is listed");
        assert_eq!(ship.insert.as_deref(), Some("[[>ship]]"), "the / list puts the chip in");
        assert_eq!(super::super::tools::command_text(ship), "[[>ship]]", "and so does the + list");
        let clear = listed.iter().find(|c| c.name.as_ref() == "/clear").expect("a built-in");
        assert_eq!(super::super::tools::command_text(clear), "/clear", "a built-in stays the words the app acts on");
    }

    /// Owner, Nov 5 2026: a tool, a skill or a file links inline in the message the old app's way. The draft tokens
    /// become the kept `[[icon:Name]]` form, each opens its own place, and the send's "Attached file" lines stay out of
    /// the drawn text.
    #[test]
    fn a_tool_skill_and_file_go_inline_and_each_opens_its_place() {
        let draft = format!("{} the flows in {} with {} [[not a tool]]", tool_token("Research"), file_token("plan.pdf"), skill_token("web-research"));
        assert_eq!(shown(&draft), "[[search:Research]] the flows in [[file:plan.pdf]] with [[sparkle:web-research]] [[not a tool]]");
        assert_eq!(kind_of("search", "Research"), RefKind::Tool);
        assert_eq!(kind_of("wand", "review"), RefKind::Skill, "the old app's skill chips read too");
        assert_eq!(kind_of("file", "plan.pdf"), RefKind::File);
        assert_eq!(glyph("file", "plan.pdf"), "file-text");
        assert_eq!(ref_route(RefKind::Tool, "Routine"), Some(nova_shell::Route::Automations));
        assert_eq!(ref_route(RefKind::Tool, "Automation"), Some(nova_shell::Route::Automations), "a chat written before the rename still opens it");
        assert_eq!(ref_route(RefKind::Skill, "web-research"), Some(nova_shell::Route::Page("skills".into())));
        assert_eq!(ref_route(RefKind::File, "plan.pdf"), None, "a file opens through the thread");
        let (text, paths) = attached("[[file:plan.pdf]] please\n\nAttached file: C:/work/plan.pdf");
        assert_eq!((text.as_str(), paths), ("[[file:plan.pdf]] please", vec![PathBuf::from("C:/work/plan.pdf")]));
        assert!(has_refs(&[Span::Text("see [[file:plan.pdf]]".into())]));
        assert!(!has_refs(&[Span::Text("see [plan]".into())]));
    }

    /// Review 15 #6 (Max, Nov 24): a message sent with the old wording ("Attached files, read them with your tools:"
    /// then `@C:\...` paths) shows each file as its chip; the instruction and the raw paths never reach the drawn text.
    #[test]
    fn the_old_attached_files_instruction_draws_as_chips_not_raw_text() {
        let sent = "look at these\n\nAttached files, read them with your tools:\n@C:\\Users\\pcuser\\Desktop\\shot one.png\n@C:/work/plan.pdf";
        let (text, paths) = attached(sent);
        assert_eq!(text, "look at these [[file:shot one.png]] [[file:plan.pdf]]");
        assert_eq!(paths, vec![PathBuf::from("C:\\Users\\pcuser\\Desktop\\shot one.png"), PathBuf::from("C:/work/plan.pdf")]);
        assert!(!text.contains("read them with your tools") && !text.contains('@'));
        let inline = attached("Attached files, read them with your tools: @C:/a/b.png @C:/a/c.txt").0;
        assert_eq!(inline, "[[file:b.png]] [[file:c.txt]]", "the paths on the header's own line too");
        assert!(has_refs(&[Span::Text(sent.into())]), "so the message draws through flow, as chips");
        assert_eq!(kind_of("file", "shot one.png"), RefKind::File);
        assert_eq!(file_for(&paths, "shot one.png"), Some(paths[0].clone()), "the chip opens its file, even a Windows path");
    }

    /// The draft's chips: each valid token in order with its range, kind and name; a stray `[[` or an unknown name is
    /// text, and each whole token is one chip (glyph, name, x) while a token inside more text is none.
    #[test]
    fn a_draft_lists_its_references_in_order() {
        let draft = format!("Compare {} [[nope]] with {} [[", file_token("checklist.csv"), tool_token("Research"));
        let refs: Vec<(String, String, String)> = draft_refs(&draft).into_iter().map(|(r, i, n)| (draft[r].to_string(), i, n)).collect();
        assert_eq!(refs, [("[[+checklist.csv]]".to_string(), "file".to_string(), "checklist.csv".to_string()), ("[[Research]]".into(), "search".into(), "Research".into())]);
        assert!(draft_refs("no refs [here]").is_empty());
        assert_eq!(atom("[[+checklist.csv]]"), Some(Atom { icon: "table", label: "checklist.csv".into(), tone: AtomTone::File, removable: true }));
        assert_eq!(atom("[[Research]]").map(|a| a.label), Some("Research".into()));
        assert_eq!((atom("[[nope]]"), atom("x [[Research]]")), (None, None));
    }

    /// `@` tagging for Settings components and other lanes: tokens round-trip through `shown`, display cleanly in the
    /// composer and chat chips, and route to the right Settings page or thread.
    #[test]
    fn setting_and_lane_tags_parse_display_and_route() {
        let s = setting_token("Browser");
        let l = lane_token("t42", "Release checklist");
        assert_eq!(s, "[[setting:Browser]]");
        assert_eq!(l, "[[lane:t42|Release checklist]]");
        let draft = format!("Turn on {s} for {l}");
        assert_eq!(shown(&draft), draft);
        assert_eq!(kind_of("setting", "Browser"), RefKind::Setting);
        assert_eq!(kind_of("lane", "t42|Release checklist"), RefKind::Lane);
        assert_eq!(glyph("setting", "Browser"), "globe");
        assert_eq!(glyph("setting", "Permission"), "shield");
        assert_eq!(glyph("lane", "t42|Release checklist"), "git-branch");
        assert_eq!(display_name("lane", "t42|Release checklist"), "Release checklist");
        assert_eq!(atom(&l).map(|a| (a.icon, a.label.to_string())), Some(("git-branch", "Release checklist".into())));
        assert_eq!(atom(&s).map(|a| (a.icon, a.label.to_string())), Some(("globe", "Browser".into())));
        assert_eq!(ref_route(RefKind::Setting, "Browser"), Some(nova_shell::Route::SettingsPage("tools".into())));
        assert_eq!(ref_route(RefKind::Setting, "permission"), Some(nova_shell::Route::SettingsPage("privacy".into())));
        assert_eq!(ref_route(RefKind::Lane, "t42|Release checklist"), Some(nova_shell::Route::Channel("t42".into())));
        assert_eq!(ref_route(RefKind::Lane, "Release checklist"), None);
        assert!(setting_mentions().iter().any(|m| m.name == "Permission" && m.hint == "Setting" && m.insert.as_deref() == Some("[[setting:Permission]]")));
    }
}
