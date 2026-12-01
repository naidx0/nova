//! A new thread's name (verify pass r1; T3 Code names a thread from its first exchange): once the first reply ends, the
//! thread's own agent names it on that agent's cheapest model (`Api::name_thread`; the person may pick another agent in
//! Settings, Coding apps) and picks its icon, off the UI thread. A title the person changed in the meantime is never
//! replaced, and with no agent that names the first line stays the name.

use std::sync::Arc;

use gpui::Context;
use nova_data::seq_shell::naming::Named;
use nova_data::{async_channel, Api};

use super::view::ThreadView;

/// Names thread `id` (created as `made`) from its first `prompt` and `reply` on its own agent, and applies the name
/// unless the person renamed it meanwhile. Returns the new title when it renamed.
pub async fn name_and_apply(api: &Api, id: i64, prompt: String, reply: String, made: &str) -> Option<String> {
    let named = api.name_thread(id, prompt, reply).await;
    apply(api, id, made, &named)
}

/// Applies a model's name to thread `id` while its stored title is still `made` (the one it was created with). Returns
/// the new title when it renamed.
pub fn apply(api: &Api, id: i64, made: &str, named: &Named) -> Option<String> {
    let stored = api.store.lock().ok()?.thread(id).ok()??;
    if stored.title != made {
        return None;
    }
    // A coding thread stays one: the namer's kind only picks a chat's icon (Nov 27 walk, 05: "hello" in a folder was
    // filed as Chat).
    if stored.topic != "code" {
        let _ = api.thread_set_topic(id, named.topic.clone());
    }
    let title = named.title.as_ref().map(|t| t.trim()).filter(|t| !t.is_empty())?;
    api.thread_rename(id, title.to_string()).ok()?;
    Some(title.to_string())
}

/// A thread still named after a greeting ("hello") is named again from the next message that asks for something
/// (CHECK 1255, S-5: the greeting's first line would otherwise stay the title).
pub fn names_again(title: &str, text: &str) -> bool {
    use nova_data::sequence_core::naming::asks_something;
    !asks_something(title) && asks_something(text)
}

/// The store key set once [`repair_greeting_titles`] has run on it.
pub const GREETING_REPAIR: &str = "repairs.greeting-titles";

/// Max's 17:39 walk (01): a thread started with "hello" before the greeting rule kept the title the namer took from the
/// agent's aside ("Project folder check"). Once per store, such a chat takes its greeting back as its title, so its
/// next real ask names it ([`names_again`]); a title that came from a real ask is left alone, and the marker keeps a
/// later rename by the person from ever being undone. Returns how many it renamed.
pub fn repair_greeting_titles(api: &Api) -> usize {
    use nova_data::sequence_core::naming::asks_something;
    if api.store.lock().ok().and_then(|s| s.kv(GREETING_REPAIR).ok().flatten()).is_some() {
        return 0;
    }
    let mut n = 0;
    for t in api.list_threads().unwrap_or_default().into_iter().filter(|t| t.kind == "chat") {
        let first = api.store.lock().ok().and_then(|s| s.messages(t.id, 0, 20).ok()).and_then(|m| m.into_iter().find(|m| m.role == "user" && m.kind == "text")).map(|m| m.body.trim().to_string());
        let Some(first) = first.filter(|f| !f.is_empty() && !asks_something(f)) else { continue };
        if t.title != first && asks_something(&t.title) && api.thread_rename(t.id, first).is_ok() {
            n += 1;
        }
    }
    if let Ok(s) = api.store.lock() {
        let _ = s.set_kv(GREETING_REPAIR, "done");
    }
    n
}

/// [`repair_greeting_titles`] on the app's store, off the UI thread, at launch; the sidebar's next rebuild shows it.
pub fn repair_at_launch(cx: &gpui::App) {
    let Some(api) = nova_data::api(cx) else { return };
    nova_data::seq_shell::rt::spawn(async move {
        repair_greeting_titles(&api);
    });
}

impl ThreadView {
    /// Names thread `id` from its first message and reply, then redraws its header and the sidebar.
    pub(super) fn name_thread(&mut self, api: Arc<Api>, id: i64, prompt: String, reply: String, made: String, cx: &mut Context<Self>) {
        let (tx, rx) = async_channel::bounded(1);
        nova_data::seq_shell::rt::spawn(async move {
            let _ = tx.try_send(name_and_apply(&api, id, prompt, reply, &made).await);
        });
        cx.spawn(async move |this, cx| {
            let Ok(Some(title)) = rx.recv().await else { return };
            this.update(cx, |v, cx| {
                if v.real_thread() == Some(id) {
                    v.model.name = title.clone().into();
                    // A rename keeps the kind: only a channel's name takes "#".
                    let channel = v.model.placeholder.starts_with("Message #");
                    v.model.placeholder = super::real::room_placeholder(channel, &title, v.model.members.as_ref()).into();
                }
                super::turn::announce("thread://spawned", id, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(title: Option<&str>) -> Named {
        Named { title: title.map(str::to_string), topic: "code".into() }
    }

    fn boot(cx: &mut gpui::TestAppContext, tag: &str) -> Arc<Api> {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp(tag), cx));
        cx.update(|cx| nova_data::api(cx).unwrap())
    }

    #[gpui::test]
    fn a_new_thread_takes_the_models_name_unless_the_person_renamed_it(cx: &mut gpui::TestAppContext) {
        let api = boot(cx, "naming-apply");
        let made = "fix the login bug on the signup page";
        let id = api.create_thread(made.into(), "claude".into(), Some("chat".into()), None, None).unwrap();
        assert_eq!(apply(&api, id, made, &named(None)), None, "no title from the model keeps the first line");
        assert_eq!(api.store.lock().unwrap().thread(id).unwrap().unwrap().title, made);
        assert_eq!(apply(&api, id, made, &named(Some("Signup login fix"))).as_deref(), Some("Signup login fix"));
        assert_eq!(api.store.lock().unwrap().thread(id).unwrap().unwrap().title, "Signup login fix");
        // The person's own name wins: a late answer never replaces it.
        api.thread_rename(id, "Mine".into()).unwrap();
        assert_eq!(apply(&api, id, made, &named(Some("Other"))), None);
        assert_eq!(api.store.lock().unwrap().thread(id).unwrap().unwrap().title, "Mine");
    }

    /// Max's 17:39 walk (01): an old chat named from the aside to its "hello" takes the greeting back once; one named
    /// from a real ask keeps its name, and a rename after the repair is never undone.
    #[gpui::test]
    fn an_old_thread_named_from_a_greeting_takes_it_back_once(cx: &mut gpui::TestAppContext) {
        let api = boot(cx, "naming-repair-greeting");
        let said = |text: &str, title: &str| {
            let id = api.create_thread(text.into(), "claude".into(), None, None, None).unwrap();
            api.store.lock().unwrap().add_message(id, "user", "text", text).unwrap();
            api.thread_rename(id, title.into()).unwrap();
            id
        };
        let hello = said("hello", "Project folder check");
        let asked = said("fix the login redirect", "Fix login redirect");
        let title = |id: i64| api.store.lock().unwrap().thread(id).unwrap().unwrap().title;
        assert_eq!(repair_greeting_titles(&api), 1);
        assert_eq!((title(hello).as_str(), title(asked).as_str()), ("hello", "Fix login redirect"));
        api.thread_rename(hello, "Folder notes".into()).unwrap();
        assert_eq!(repair_greeting_titles(&api), 0, "once per store");
        assert_eq!(title(hello), "Folder notes", "the person's rename stays");
    }

    /// Walk Nov 27 1255 (S4, 05/06): a coding thread started with "hello" in a folder was filed under Chat, because the
    /// namer's kind for the greeting ("chat") replaced the code topic New gave it. It stays a coding thread.
    #[gpui::test]
    fn a_coding_thread_stays_one_whatever_kind_the_namer_says(cx: &mut gpui::TestAppContext) {
        let api = boot(cx, "naming-keeps-code");
        let id = api.create_thread("hello".into(), "claude".into(), Some("chat".into()), Some("/x/site".into()), None).unwrap();
        api.thread_set_topic(id, "code".into()).unwrap();
        let chat = Named { title: None, topic: "chat".into() };
        apply(&api, id, "hello", &chat);
        let t = api.store.lock().unwrap().thread(id).unwrap().unwrap();
        assert_eq!(t.topic, "code");
        assert_eq!(crate::real::room_kind(&t), nova_shell::Kind::Code, "filed under Threads as a coding thread");
        // A plain chat still takes the namer's kind for its icon.
        let plain = api.create_thread("plan the week".into(), "claude".into(), Some("chat".into()), None, None).unwrap();
        apply(&api, plain, "plan the week", &Named { title: None, topic: "plan".into() });
        assert_eq!(api.store.lock().unwrap().thread(plain).unwrap().unwrap().topic, "plan");
    }

    /// CHECK 1255 (S-5): "hello", then a real ask: the greeting kept its first line as the name, and the ask names it.
    #[gpui::test]
    fn a_greeting_then_a_real_ask_names_the_thread_from_the_ask(cx: &mut gpui::TestAppContext) {
        let api = boot(cx, "naming-after-greeting");
        let id = api.create_thread("hello".into(), "claude".into(), Some("chat".into()), None, None).unwrap();
        let parse = |raw: &str, request: &str, reply: &str| {
            let n = nova_data::sequence_core::naming::parse_named(raw, request, reply);
            Named { title: n.title, topic: n.topic.into() }
        };
        let first = parse("Launch folder check\nchat", "hello", "Hi! What should I work on?");
        assert_eq!(apply(&api, id, "hello", &first), None, "a greeting takes no name from the reply");
        assert!(names_again("hello", "fix the login redirect on the signup page"));
        assert!(!names_again("hello", "thanks!"), "another greeting waits for a real ask");
        assert!(!names_again("Signup login fix", "and the reset page too"), "a real name stays");
        let next = parse("Signup login redirect\ncode", "fix the login redirect on the signup page", "Done.");
        assert_eq!(apply(&api, id, "hello", &next).as_deref(), Some("Signup login redirect"));
    }

    /// Contract change (Max, Nov 30 19:28: "Make sure Agent's also configured the title"; it tested the agent list a
    /// title was asked of, which named a Codex thread on Claude whenever both were signed in): on a fresh install
    /// (the fake CLIs found, no account added, no title model set up), the first reply's end names each thread by its
    /// own agent, the fake Claude in sentence case and the fake Codex in title case; the person's pick in Settings
    /// names every thread; a rename made before the answer comes back wins.
    #[gpui::test]
    fn the_threads_own_agent_names_it_out_of_the_box_and_a_rename_wins(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("naming-own-agent"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let ask = "can you fix the login redirect on the settings page";
        let reply = "Done. The guard read a stale route.";
        let made = |agent: &str| api.create_thread(ask.into(), agent.into(), Some("chat".into()), None, None).unwrap();
        let title = |id: i64| api.store.lock().unwrap().thread(id).unwrap().unwrap().title;
        let name = |id: i64| nova_data::seq_shell::rt::block_on(name_and_apply(&api, id, ask.into(), reply.into(), ask));
        let (claude, codex) = (made("claude"), made("codex"));
        assert_eq!(name(claude).as_deref(), Some("Fix login redirect settings"));
        assert_eq!(name(codex).as_deref(), Some("Fix Login Redirect Settings"), "a Codex thread is named by Codex");
        assert_eq!((title(claude), title(codex)), ("Fix login redirect settings".to_string(), "Fix Login Redirect Settings".to_string()));
        assert_eq!(api.thread_namers(), ["claude", "codex"], "Settings offers the agents found that name");
        api.set_thread_namer(Some("claude")).unwrap();
        let picked = made("codex");
        assert_eq!(name(picked).as_deref(), Some("Fix login redirect settings"), "the person's pick names every thread");
        api.set_thread_namer(None).unwrap();
        let mine = made("claude");
        api.thread_rename(mine, "Login fix".into()).unwrap();
        assert_eq!(name(mine), None, "the person's rename wins");
        assert_eq!(title(mine), "Login fix");
    }
}
