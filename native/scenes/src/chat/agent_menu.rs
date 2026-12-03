//! The thread's agent's own slash commands and mode (ACP `commands` and `mode` events) in the composer: its commands
//! under Nova's in the `/` list, its mode after the model in the tail. What is kept and how an agent's words are cleaned
//! is `sequence_core::agent_commands`.
use std::rc::Rc;

use gpui::{App, SharedString, WeakEntity};
use nova_data::sequence_core::AgentCommand;
use nova_data::serde_json::{self, Value};
use nova_kit::controls::composer::{Command, CommandKind};

use super::data::{self, Kind};
use super::view::ThreadView;

/// What the menu and the tail read for a thread: its id (none before its first send), its agent and its folder (New's
/// own pick before the thread is made). None where an agent's own commands have no place, the same turns that never
/// send one bare: a room (whose agent would `/review` go to?), a DM (a person's, or a Pilot's, whose turns are the
/// Pilot's), a thread that runs or will be made on another computer (this computer's list is not that agent's there),
/// or no agent.
pub fn scope(v: &ThreadView) -> Option<(Option<i64>, String, Option<String>)> {
    if v.room() || v.run_on.is_some() || v.model.kind == Kind::Dm {
        return None;
    }
    let new = v.model.kind == Kind::NewThread;
    if new && v.new_computer.is_some() {
        return None;
    }
    let r = v.model.real.as_ref().filter(|r| !r.agent.is_empty() && r.group.is_none())?;
    let folder = if new { v.new_folder.as_ref().map(|(_, path)| path.clone()) } else { r.project.clone() };
    Some((r.thread_id, r.agent.clone(), folder))
}

/// The agent's commands as `/` rows after Nova's own, leaving out a name Nova already lists (Nova acts on it first).
pub fn rows(list: &[AgentCommand], nova: &[Command]) -> Vec<Command> {
    list.iter()
        .filter(|c| !nova.iter().any(|n| n.name.trim_start_matches('/').eq_ignore_ascii_case(&c.name)))
        .map(|c| {
            let description = match (c.description.is_empty(), c.hint.as_deref()) {
                (_, None) => c.description.clone(),
                (true, Some(h)) => h.to_string(),
                (false, Some(h)) => format!("{} ({h})", c.description),
            };
            Command { name: format!("/{}", c.name).into(), description: description.into(), immediate: false, kind: CommandKind::Agent, insert: None }
        })
        .collect()
}

/// The agent's name as the model picker shows it ("Gemini CLI"), its id when the registry does not know it.
pub fn group_title(kind: &str) -> SharedString {
    let list = nova_data::sequence_core::providers::registry();
    list.provider(kind).map(|p| crate::pages::foundations::model_menu::agent_label(&p.name)).unwrap_or_else(|| kind.to_string()).into()
}

/// The `/` list as it opens: Nova's, then the thread's agent's own under its name.
pub fn fresh(view: &WeakEntity<ThreadView>, cx: &mut App) -> (Rc<Vec<Command>>, SharedString) {
    let nova = data::shared_commands(cx);
    let scope = view.upgrade().and_then(|v| scope(v.read(cx)));
    let (Some((thread, kind, folder)), Some(api)) = (scope, nova_data::api(cx)) else { return (nova, SharedString::default()) };
    let listed = api.store.lock().map(|s| s.agent_commands(thread, &kind, folder.as_deref())).unwrap_or_default();
    let theirs = rows(&listed, &nova);
    if theirs.is_empty() {
        return (nova, SharedString::default());
    }
    let mut all = (*nova).clone();
    all.extend(theirs);
    (Rc::new(all), group_title(&kind))
}

/// A live `commands` or `mode` event of the thread's turn: kept and, for a mode, said in the tail at once.
pub fn note(v: &ThreadView, ev: &Value, cx: &mut App) {
    let ty = ev.get("type").and_then(Value::as_str);
    if !matches!(ty, Some("commands" | "mode")) {
        return;
    }
    let (Some((thread, kind, folder)), Some(api)) = (scope(v), nova_data::api(cx)) else { return };
    let Ok(s) = api.store.lock() else { return };
    if ty == Some("commands") {
        let list: Vec<AgentCommand> = ev.get("commands").cloned().and_then(|c| serde_json::from_value(c).ok()).unwrap_or_default();
        let _ = s.agent_commands_note(thread, &kind, folder.as_deref(), &list);
        return;
    }
    let id = ev.get("mode").and_then(Value::as_str).unwrap_or_default();
    let name = ev.get("name").and_then(Value::as_str);
    if let Some(t) = thread {
        let _ = s.agent_mode_note(t, &kind, id, name);
    }
    drop(s);
    let shown = nova_data::sequence_core::agent_commands::mode_words(id, name).map(|w| (SharedString::from(kind), SharedString::from(w)));
    v.composer.update(cx, |c, cx| c.set_agent_mode_of(shown, cx));
}

/// The mode a thread opens with, and its agent: the one its agent last said in it. None before a thread is stored, in a
/// group, or for a thread on another computer.
pub fn opened_mode(model: &data::ThreadModel, remote: bool, cx: &App) -> Option<(SharedString, SharedString)> {
    let r = model.real.as_ref().filter(|r| !r.agent.is_empty() && r.group.is_none())?;
    if remote || model.kind == Kind::Group {
        return None;
    }
    let api = nova_data::api(cx)?;
    let words = api.store.lock().ok()?.agent_mode_words(r.thread_id?, &r.agent)?;
    Some((r.agent.clone().into(), words.into()))
}
