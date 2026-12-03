//! The thread's agent's own slash commands and mode in the composer (`agent_menu`): driven through real turns on the fake
//! ACP agent (`tests/fixtures/fake-bins/fake-acp`), with planted store values for what an agent could send.
#![cfg(test)]
use gpui::{AppContext, Entity, TestAppContext, VisualTestContext};
use nova_data::sequence_core::AgentCommand;
use nova_kit::controls::composer::CommandKind;

use nova_data::sequence_core::agent_commands::{self as agent_menu, clean, clean_name, clean_text, parse};
use super::data::{self, Kind};
use super::view::ThreadView;

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
}

/// The fakes, with Gemini CLI as the fake ACP agent.
fn clis() -> Vec<nova_data::sequence_core::detect::DetectedCli> {
    let mut all = nova_data::testing::fake_clis();
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins");
    let path = dir.join(if cfg!(windows) { "fake-acp.cmd" } else { "fake-acp" });
    all.push(nova_data::sequence_core::detect::DetectedCli { kind: "gemini".into(), name: "Gemini CLI".into(), path });
    all
}

struct Booted {
    api: std::sync::Arc<nova_data::Api>,
    dir: nova_data::testing::TestDir,
}

fn boot(cx: &mut TestAppContext, tag: &str) -> Booted {
    init(cx);
    cx.executor().allow_parking();
    cx.update(|cx| nova_data::install(nova_data::testing::boot_with_clis(tag, clis()), cx));
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    Booted { api, dir: nova_data::testing::TestDir::new(tag) }
}

impl Booted {
    /// A stored thread on `agent` in the test's folder `folder`.
    fn thread(&self, agent: &str, folder: &str) -> i64 {
        let f = self.dir.path().join(folder);
        std::fs::create_dir_all(&f).unwrap();
        self.api.create_thread("Commands".into(), agent.into(), None, Some(f.to_string_lossy().into_owned()), None).unwrap()
    }
}

/// Thread `id` opened in a window of its own.
fn open(cx: &mut TestAppContext, id: i64) -> (Entity<ThreadView>, &mut VisualTestContext) {
    let key = crate::real::thread_key(id);
    cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx))
}

/// Thread `id` opened again in the same window's app (a reopen).
fn reopen(cx: &mut VisualTestContext, id: i64) -> Entity<ThreadView> {
    let key = crate::real::thread_key(id);
    cx.update(|_, cx| {
        let model = data::source(cx).thread(&key);
        cx.new(|cx| ThreadView::new(model, cx))
    })
}

fn send(view: &Entity<ThreadView>, text: &str, cx: &mut VisualTestContext) {
    let composer = view.read_with(cx, |v, _| v.composer.clone());
    composer.update(cx, |c, cx| {
        c.set_text(text, cx);
        c.send(cx);
    });
}

/// Types `/<name>`, picks the agent's row of that name from the open menu, adds `rest` and sends: what a person does.
fn pick_send(view: &Entity<ThreadView>, name: &str, rest: &str, cx: &mut VisualTestContext) {
    let composer = view.read_with(cx, |v, _| v.composer.clone());
    composer.update(cx, |c, cx| c.set_text(&format!("/{name}"), cx));
    cx.run_until_parked();
    let row = composer.read_with(cx, |c, _| c.command_matches(name).iter().position(|c| c.kind == CommandKind::Agent && c.name == format!("/{name}")));
    let row = row.unwrap_or_else(|| panic!("/{name} is in the menu"));
    composer.update(cx, |c, cx| c.pick(row, cx));
    let picked = composer.read_with(cx, |c, cx| c.text(cx));
    assert_eq!(picked, format!("/{name} "), "the pick fills the box");
    composer.update(cx, |c, cx| {
        c.set_text(&format!("{picked}{rest}"), cx);
        c.send(cx);
    });
}

fn idle(view: &Entity<ThreadView>, cx: &mut VisualTestContext) {
    for _ in 0..600 {
        cx.run_until_parked();
        if view.read_with(cx, |v, _| v.turn.is_idle()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("the turn did not end");
}

/// What "/" lists as the box's agent's own commands, with their group's title; the menu is closed again after.
fn slash(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> (Vec<String>, String, Vec<String>) {
    let composer = view.read_with(cx, |v, _| v.composer.clone());
    composer.update(cx, |c, cx| c.set_text("/", cx));
    cx.run_until_parked();
    let got = composer.read_with(cx, |c, _| {
        let all = c.command_matches("");
        let theirs: Vec<String> = all.iter().filter(|c| c.kind == CommandKind::Agent).map(|c| c.name.to_string()).collect();
        let first_agent = all.iter().position(|c| c.kind == CommandKind::Agent).unwrap_or(all.len());
        assert!(all[first_agent..].iter().all(|c| c.kind == CommandKind::Agent), "the agent's rows come after the app's own");
        (theirs, c.agent_group.to_string(), all.iter().map(|c| format!("{} {}", c.name, c.description)).collect())
    });
    composer.update(cx, |c, cx| c.set_text("", cx));
    cx.run_until_parked();
    got
}

fn mode(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |v, cx| v.composer.read(cx).agent_mode().map(|m| m.to_string()))
}

/// The mode as the tail last drew it (none when it was not drawn).
fn drawn_mode(view: &Entity<ThreadView>, cx: &mut VisualTestContext) -> Option<String> {
    cx.run_until_parked();
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    view.read_with(cx, |v, cx| v.composer.read(cx).shown_mode())
}

/// A direction or format character by its code, built here so the source holds none the UI's fonts would be asked for.
fn ch(code: u32) -> char {
    char::from_u32(code).unwrap()
}

fn cmd(name: &str) -> AgentCommand {
    AgentCommand { name: name.into(), description: String::new(), hint: None }
}

/// A Gemini thread lists nothing of its agent's before the agent said its commands; after its first turn "/" lists them
/// after Nova's, under the agent's name as the picker says it, the argument's hint beside its words.
#[gpui::test]
fn an_acp_threads_commands_show_under_novas_after_its_first_turn(cx: &mut TestAppContext) {
    let b = boot(cx, "agent-menu-first-turn");
    let id = b.thread("gemini", "alpha");
    let (view, cx) = open(cx, id);
    assert_eq!(slash(&view, cx).0, Vec::<String>::new(), "control: nothing reported yet");
    std::env::set_var("FAKE_ACP_FIDELITY", "1");
    send(&view, "hi", cx);
    idle(&view, cx);
    let (theirs, group, all) = slash(&view, cx);
    assert_eq!(theirs, ["/review", "/search"]);
    assert_eq!(group, "Gemini CLI", "the agent's name, never its id");
    assert!(all.iter().any(|r| r == "/search Search the web (query to search for)"), "{all:?}");
}

/// The list an agent reported is kept per folder: a second thread on the same agent in another folder lists none of it
/// before its own first turn, one in the same folder does; and a thread whose agent reported keeps its own list.
#[gpui::test]
fn a_second_thread_lists_only_its_own_folders_commands_before_its_first_turn(cx: &mut TestAppContext) {
    let b = boot(cx, "agent-menu-folders");
    let first = b.thread("gemini", "alpha");
    let (view, cx) = open(cx, first);
    std::env::set_var("FAKE_ACP_FIDELITY", "1");
    send(&view, "hi", cx);
    idle(&view, cx);
    let other = reopen(cx, b.thread("gemini", "beta"));
    assert_eq!(slash(&other, cx).0, Vec::<String>::new(), "another folder: nothing of the first's");
    let same = b.thread("gemini", "alpha");
    let same_view = reopen(cx, same);
    assert_eq!(slash(&same_view, cx).0, ["/review", "/search"], "the same folder: the agent's list there");
    // Another report in that folder: the thread that reported keeps its own, the one that has not takes the new.
    let folder = b.dir.path().join("alpha").to_string_lossy().into_owned();
    let planted = nova_data::serde_json::to_string(&vec![cmd("deploy")]).unwrap();
    b.api.store.lock().unwrap().set_kv(&agent_menu::folder_key("gemini", Some(&folder)), &planted).unwrap();
    assert_eq!(slash(&view, cx).0, ["/review", "/search"], "its own report wins");
    assert_eq!(slash(&same_view, cx).0, ["/deploy"], "control: the folder's latest");
}

/// An agent's command named like one of Nova's is left out (Nova acts on it first); Nova's is listed once.
#[gpui::test]
fn an_agent_command_named_like_novas_is_left_out(cx: &mut TestAppContext) {
    let b = boot(cx, "agent-menu-clash");
    let id = b.thread("gemini", "alpha");
    let folder = b.dir.path().join("alpha").to_string_lossy().into_owned();
    let planted = nova_data::serde_json::to_string(&vec![cmd("btw"), cmd("MODEL"), cmd("stop"), cmd("review")]).unwrap();
    b.api.store.lock().unwrap().set_kv(&agent_menu::folder_key("gemini", Some(&folder)), &planted).unwrap();
    let (view, cx) = open(cx, id);
    let (theirs, _, all) = slash(&view, cx);
    assert_eq!(theirs, ["/review"]);
    assert_eq!(all.iter().filter(|r| r.starts_with("/btw ")).count(), 1, "the app's /btw once: {all:?}");
}

/// What an agent sends is untrusted: a command needs a plain name, its words are one line without control or
/// direction characters and cut short, the list is bounded, and a stored value that does not read is no list.
#[test]
fn an_agents_words_are_cleaned_before_they_are_kept_or_drawn() {
    for (name, kept) in [
        ("review", Some("review")),
        ("/review", Some("review")),
        ("ns:cmd_1-x", Some("ns:cmd_1-x")),
        ("re view", None),
        ("rm;ls", None),
        ("r\u{e9}view", None),
        ("", None),
        ("/", None),
    ] {
        assert_eq!(clean_name(name).as_deref(), kept, "{name:?}");
    }
    assert_eq!(clean_name(&"a".repeat(agent_menu::NAME_MAX)).map(|n| n.len()), Some(agent_menu::NAME_MAX));
    assert_eq!(clean_name(&"a".repeat(agent_menu::NAME_MAX + 1)), None, "too long");
    assert_eq!(clean_text("Review\nthe branch", 160), "Review", "one line");
    assert_eq!(clean_text("\n\nsecond", 160), "second", "the first line with words");
    let planted = format!("a{}b\u{0007}c{}d{}e", ch(0x202E), ch(0x200B), ch(0x2066));
    assert_eq!(clean_text(&planted, 160), "abcde", "no direction or control characters");
    let long = clean_text(&"x".repeat(500), agent_menu::TEXT_MAX);
    assert_eq!(long.chars().count(), agent_menu::TEXT_MAX);
    assert!(long.ends_with('\u{2026}'), "cut with an ellipsis");
    let many: Vec<AgentCommand> = (0..250).map(|i| cmd(&format!("c{i}"))).collect();
    assert_eq!(clean(&many).len(), agent_menu::MAX_COMMANDS, "at most this many");
    let mixed = vec![
        cmd("ok"),
        cmd("OK"),
        cmd("bad name"),
        AgentCommand { name: "find".into(), description: format!("Find{} it\nnow", ch(0x202E)), hint: Some("what\u{0000} to find\nmore".into()) },
    ];
    assert_eq!(
        clean(&mixed),
        vec![cmd("ok"), AgentCommand { name: "find".into(), description: "Find it".into(), hint: Some("what to find".into()) }]
    );
    for stored in ["not json", "{\"name\":\"x\"}", "[1, 2]", "", "[{\"description\":\"no name\"}]"] {
        assert_eq!(parse(stored), Vec::<AgentCommand>::new(), "{stored:?} is no list");
    }
    assert_eq!(parse("[{\"name\":\"ok\"},{\"name\":\"bad name\"}]"), vec![cmd("ok")], "a stored list is cleaned again");
}

/// Planted bad values in the store: a list that does not read lists nothing, a mode that does not read says none, a mode
/// name with direction characters and lines is drawn clean; nothing crashes.
#[gpui::test]
fn planted_bad_values_in_the_store_list_nothing_and_never_crash(cx: &mut TestAppContext) {
    let b = boot(cx, "agent-menu-planted");
    let id = b.thread("gemini", "alpha");
    let folder = b.dir.path().join("alpha").to_string_lossy().into_owned();
    {
        let s = b.api.store.lock().unwrap();
        s.set_kv(&agent_menu::folder_key("gemini", Some(&folder)), "{{garbage").unwrap();
        s.set_kv(&agent_menu::thread_mode_key(id), "[not a mode").unwrap();
    }
    let (view, cx) = open(cx, id);
    assert_eq!(slash(&view, cx).0, Vec::<String>::new(), "no list");
    assert_eq!(mode(&view, cx), None, "no mode");
    let planted = nova_data::serde_json::json!({ "agent": "gemini", "mode": "arch", "name": format!("{}Arch\nitect", ch(0x202E)) }).to_string();
    b.api.store.lock().unwrap().set_kv(&agent_menu::thread_mode_key(id), &planted).unwrap();
    let again = reopen(cx, id);
    assert_eq!(mode(&again, cx).as_deref(), Some("Arch"), "one clean line");
}

/// A picked agent command goes out as written: sent at once, and queued behind a running turn.
#[gpui::test]
fn a_picked_agent_command_is_sent_as_written_and_queued_unchanged(cx: &mut TestAppContext) {
    let b = boot(cx, "agent-menu-sent");
    let log = b.dir.path().join("prompts.jsonl");
    std::env::set_var("FAKE_PROMPT_LOG", &log);
    std::env::set_var("FAKE_ACP_FIDELITY", "1");
    std::env::set_var("FAKE_ACP_SLOW", "2");
    let id = b.thread("gemini", "alpha");
    let folder = b.dir.path().join("alpha").to_string_lossy().into_owned();
    b.api.store.lock().unwrap().agent_commands_note(None, "gemini", Some(&folder), &[cmd("review"), cmd("search")]).unwrap();
    let (view, cx) = open(cx, id);
    send(&view, "hi", cx);
    cx.run_until_parked();
    assert!(view.read_with(cx, |v, _| v.turn.is_running()), "control: the first turn still runs");
    pick_send(&view, "review", "the branch", cx);
    cx.run_until_parked();
    view.update(cx, |v, cx| v.reload_goal(cx));
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |v, _| v.model.real.as_ref().unwrap().queue_ids.len()), 1, "the command waits in the queue");
    view.update(cx, |v, cx| v.send_queued(0, nova_data::seq_shell::chat::SendVerb::Queue, cx));
    let prompts = |log: &std::path::Path| -> Vec<String> {
        std::fs::read_to_string(log).unwrap_or_default().lines().map(|l| nova_data::serde_json::from_str::<nova_data::serde_json::Value>(l).unwrap()["text"].as_str().unwrap_or_default().to_string()).collect()
    };
    // The queue is sent when the turn has ended, on the view's clock.
    for _ in 0..400 {
        cx.executor().advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
        if prompts(&log).iter().any(|p| p.contains("/review the branch")) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    idle(&view, cx);
    pick_send(&view, "search", "cats", cx);
    idle(&view, cx);
    // A second thread in the folder: its very first message, in a fresh session, is the command.
    let second = b.thread("gemini", "alpha");
    let fresh = reopen(cx, second);
    pick_send(&fresh, "review", "first", cx);
    idle(&fresh, cx);
    let given = prompts(&log);
    assert_eq!(given.iter().filter(|p| *p == "/review the branch").count(), 1, "queued, it reaches the agent as written: {given:#?}");
    assert_eq!(given.iter().filter(|p| *p == "/search cats").count(), 1, "sent at once, the same: {given:#?}");
    assert_eq!(given.iter().filter(|p| *p == "/review first").count(), 1, "a fresh session's first prompt, the same: {given:#?}");
    assert!(given.iter().any(|p| p.contains("hi") && !p.starts_with("hi")), "control: an ordinary message is wrapped: {given:#?}");
}

/// A room, and a thread that runs on another computer, list none of this computer's agent commands. Control: the same
/// thread here lists them.
#[gpui::test]
fn a_room_or_another_computer_lists_no_agent_commands(cx: &mut TestAppContext) {
    let b = boot(cx, "agent-menu-rooms");
    let id = b.thread("gemini", "alpha");
    let folder = b.dir.path().join("alpha").to_string_lossy().into_owned();
    let planted = nova_data::serde_json::to_string(&vec![cmd("review")]).unwrap();
    b.api.store.lock().unwrap().set_kv(&agent_menu::folder_key("gemini", Some(&folder)), &planted).unwrap();
    let (view, cx) = open(cx, id);
    assert_eq!(slash(&view, cx).0, ["/review"], "control: here");
    view.update(cx, |v, _| v.run_on = Some(("peer-1".into(), "Studio Mac".into())));
    assert_eq!(slash(&view, cx).0, Vec::<String>::new(), "on another computer");
    view.update(cx, |v, _| {
        v.run_on = None;
        v.model.kind = Kind::Group;
    });
    assert_eq!(slash(&view, cx).0, Vec::<String>::new(), "a room");
}

/// New lists the commands its agent reported in New's own folder, before the thread is made; with a linked computer
/// picked it lists none of this computer's. A Pilot's DM lists none either (its turns are the Pilot's, never bare).
#[gpui::test]
fn new_lists_its_folders_commands_and_none_for_another_computer(cx: &mut TestAppContext) {
    let b = boot(cx, "agent-menu-new");
    let folder = b.dir.path().join("alpha");
    std::fs::create_dir_all(&folder).unwrap();
    let folder = folder.to_string_lossy().into_owned();
    b.api.store.lock().unwrap().agent_commands_note(None, "gemini", Some(&folder), &[cmd("review")]).unwrap();
    let (_root, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
    let view = cx.update(|_, cx| crate::chat::thread("new", cx));
    view.update(cx, |v, _| {
        v.model.real.as_mut().expect("New is real").agent = "gemini".into();
        v.new_folder = Some(("alpha".into(), folder.clone()));
    });
    assert_eq!(slash(&view, cx).0, ["/review"], "New's folder");
    view.update(cx, |v, _| v.new_computer = Some(("peer-1".into(), "Studio Mac".into())));
    assert_eq!(slash(&view, cx).0, Vec::<String>::new(), "New on another computer");
    view.update(cx, |v, _| {
        v.new_computer = None;
        v.model.kind = Kind::Dm;
        v.model.pilot = Some((nova_kit::icons::Mark::Lead, nova_kit::MarkState::Idle, Default::default()));
    });
    assert_eq!(slash(&view, cx).0, Vec::<String>::new(), "a Pilot's DM");
}

/// The agent's mode shows after the model as it says it, and a reopened thread keeps it. Control: a value kept for
/// another agent under the thread's id is not this thread's.
#[gpui::test]
fn the_chip_shows_the_mode_and_a_reopened_thread_keeps_it(cx: &mut TestAppContext) {
    let b = boot(cx, "agent-menu-mode");
    std::env::set_var("FAKE_ACP_FIDELITY", "1");
    std::env::set_var("FAKE_ACP_MODES", "1");
    let id = b.thread("gemini", "alpha");
    let (view, cx) = open(cx, id);
    assert_eq!(mode(&view, cx), None, "control: nothing said yet");
    send(&view, "hi", cx);
    idle(&view, cx);
    assert_eq!(mode(&view, cx).as_deref(), Some("Architect"), "the mode the agent moved to, by its name");
    assert_eq!(drawn_mode(&view, cx).as_deref(), Some("Architect"), "and drawn");
    let again = reopen(cx, id);
    assert_eq!(mode(&again, cx).as_deref(), Some("Architect"), "reopened, before any turn");
    let claude = b.thread("claude", "alpha");
    let planted = nova_data::serde_json::json!({ "agent": "gemini", "mode": "code", "name": "Code" }).to_string();
    b.api.store.lock().unwrap().set_kv(&agent_menu::thread_mode_key(claude), &planted).unwrap();
    let other = reopen(cx, claude);
    assert_eq!(mode(&other, cx), None, "another agent's value is not this thread's");
}

/// Claude Code and Codex report neither: a Claude thread lists no agent group and shows no mode after a turn.
#[gpui::test]
fn a_claude_thread_shows_no_agent_group_and_no_mode(cx: &mut TestAppContext) {
    let b = boot(cx, "agent-menu-claude");
    let id = b.thread("claude", "alpha");
    let (view, cx) = open(cx, id);
    send(&view, "hi", cx);
    idle(&view, cx);
    assert_eq!(slash(&view, cx).0, Vec::<String>::new());
    assert_eq!(mode(&view, cx), None);
}

/// Every key this keeps is under its own prefix, never the agent levels' `agent.mode.<kind>`, for any kind's name.
#[test]
fn its_keys_never_meet_the_agents_level_keys() {
    for kind in ["gemini", "mode", "thread", "commands", "x.y", ""] {
        let level = nova_data::seq_shell::agents::mode_key(kind);
        for key in [agent_menu::folder_key(kind, Some("/a/b")), agent_menu::folder_key(kind, None), agent_menu::thread_commands_key(7), agent_menu::thread_mode_key(7)] {
            assert!(key.starts_with(agent_menu::PREFIX) && !key.starts_with("agent.mode."), "{key}");
            assert_ne!(key, level);
        }
    }
    assert_eq!(agent_menu::folder_key("gemini", Some("/a/b/")), agent_menu::folder_key("gemini", Some("/a/b")), "one spelling of a folder");
}
