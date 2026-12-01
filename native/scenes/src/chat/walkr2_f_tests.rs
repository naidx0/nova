//! Round 2 after Max's Nov 27 walks, lane F: each test fails on main ccc532ec0.
#![cfg(test)]
use nova_kit::icons::Mark;

use super::data::{self, Item};

fn built(dm: bool, events: &[serde_json::Value]) -> Vec<Item> {
    let mut b = super::real::Builder::new(dm, Mark::Lead);
    b.live = true;
    let mut items = vec![Item::bubble("start a coding thread for me, call it tree drawing")];
    for (k, e) in events.iter().enumerate() {
        b.event(&mut items, e, 1_000 * k as i64);
    }
    items
}

fn steps(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .flat_map(|i| match i {
            Item::Activity { steps, .. } | Item::Message { work: Some(data::Work { steps, .. }), .. } => steps.iter().map(|s| s.text.to_string()).collect(),
            _ => vec![],
        })
        .collect()
}

/// F2: a Pilot that starts a sub-thread drew a "Started a thread tree drawing" step and, beside it, the sub-thread's own
/// session row for the same act. One event, one row: the session row stays, the step goes, in a DM and in a channel,
/// whatever the agent called it and whichever came first.
#[test]
fn f2_starting_a_sub_thread_is_one_row() {
    let ev = |label: &str, target: &str| serde_json::json!({ "type": "step", "kind": "tool", "label": label, "target": target, "status": "done" });
    let said = serde_json::json!({ "type": "text", "delta": "Starting it now." });
    for dm in [true, false] {
        for label in ["Started a thread", "Delegated to Claude", "Opened a sub-thread"] {
            let mut items = built(dm, &[said.clone(), ev("Read", "README.md"), ev(label, "tree drawing")]);
            items.push(data::spawned_item(Mark::Lead, Mark::Lead, "tree drawing", Some(42), Some(nova_shell::SessionStatus::Working), None));
            // Nova's own MCP row for the same call (`note_spawned`): "started a subagent", opening the child.
            let mut own = data::mcp_step("started a subagent");
            own.opens = Some(42);
            items.push(data::mcp_activity(Mark::Lead, &[]).with_step(own));
            super::real::fold_work(&mut items);
            let s: Vec<String> = steps(&items).into_iter().filter(|s| s != "Starting it now.").collect();
            assert_eq!(s, ["Read README.md"], "dm {dm}, {label}: only the unrelated step stays (and the words said before it): {items:?}");
            assert_eq!(items.iter().filter(|i| matches!(i, Item::Session { .. })).count(), 1, "dm {dm}, {label}: the one session row");
        }
    }
    // A step that started another sub-thread stays.
    let mut items = built(true, &[ev("Started a thread", "write the changelog")]);
    items.push(data::spawned_item(Mark::Lead, Mark::Lead, "tree drawing", Some(42), None, None));
    super::real::fold_work(&mut items);
    assert_eq!(steps(&items), ["Started a thread write the changelog"]);
}

/// F7 (Max's walk, Nov 27 17:39, 22.png: "I don't see its thinking threads inside of the sub thread whatsoever"): a
/// sub-thread's agent runs off this view (`seq-shell` live, `thread://event` on the bus), and its open view showed
/// nothing until the run ended. The view draws the same live track a turn of its own does, and the stored thread when
/// the run ends. The thread panel holds this same view (`thread_panel::child_view`).
#[gpui::test]
fn f7_a_sub_thread_shows_its_agent_working_while_it_runs(cx: &mut gpui::TestAppContext) {
    use super::data::ChatSource;
    use gpui::Entity;
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_temp("chat-f7-follow"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let t = api.store.lock().unwrap().create_thread("tree drawing", "claude", None).unwrap();
    let (view, cx) = cx.add_window_view(|_, cx| super::view::ThreadView::new(data::source(cx).thread(&crate::real::thread_key(t)), cx));
    cx.run_until_parked();
    let send = |ev: serde_json::Value, cx: &mut gpui::VisualTestContext| {
        api.events.emit("thread://event", serde_json::json!({ "thread_id": t, "event": ev }));
        cx.run_until_parked();
    };
    let state = |view: &Entity<super::view::ThreadView>, cx: &mut gpui::VisualTestContext| view.read_with(cx, |v, _| (v.thinking_ix().is_some(), steps(&v.model.items)));
    assert_eq!(state(&view, cx), (false, vec![]), "control: nothing runs yet");
    send(serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": "src/tree.rs", "status": "running" }), cx);
    let (working, track) = state(&view, cx);
    assert!(working, "the agent's working line shows while it runs");
    assert_eq!(track, ["Read src/tree.rs"], "its step is in the track");
    send(serde_json::json!({ "type": "text", "delta": "Drawing the tree now." }), cx);
    assert!(state(&view, cx).0, "still working while it speaks");
    send(serde_json::json!({ "type": "done" }), cx);
    assert!(!state(&view, cx).0, "the run ended: no working line");
}

/// F10 (walk 1255 check C-4): in a channel a Pilot answers only when called (DECISIONS, Channel), so plain talk in a
/// channel with one Pilot is stored and nothing happens, and the box said only "Message #hi": a dead room to anyone who
/// does not know the rule. With one Pilot (or one plain agent) to call, the box names it and how it answers; with
/// several or none, and anywhere but a channel, it says what it said.
#[test]
fn f10_a_one_pilot_channel_says_how_to_call_its_pilot() {
    use super::data::{AgentChip, Members};
    use nova_kit::overlays::Lead;
    let me = (gpui::SharedString::from("Sam Lee"), Lead::Avatar("SL".into(), 0));
    let room = |pilots: Vec<Mark>, agents: Vec<AgentChip>, names: &[&str]| {
        let mut everyone = vec![me.clone()];
        everyone.extend(pilots.iter().zip(names).map(|(m, n)| (gpui::SharedString::from(*n), Lead::Mark(*m))));
        Members { people: vec![("SL".into(), 0)], count: 1 + pilots.len() + agents.len(), pilots, agents, everyone, roles: vec![] }
    };
    let say = |channel: bool, m: &Members| super::real::room_placeholder(channel, "hi", Some(m));
    let lone = room(vec![Mark::Lead], vec![], &["Ada Park"]);
    assert_eq!(say(true, &lone), "Message #hi, @Ada answers when called", "one Pilot: by the name an @ takes");
    let agent = AgentChip { id: "a1".into(), name: "Codex".into(), agent: "codex".into(), model: "".into() };
    assert_eq!(say(true, &room(vec![], vec![agent], &[])), "Message #hi, @Codex answers when called", "one plain agent");
    assert_eq!(say(true, &room(vec![Mark::Lead, Mark::Scout], vec![], &["Ada Park", "Bo"])), "Message #hi", "several: no one to name");
    assert_eq!(say(true, &room(vec![], vec![], &[])), "Message #hi", "nobody to call");
    assert_eq!(say(false, &lone), "Message hi", "a chat is not a channel");
}

/// F6 (1754/03, 04: "Always allow ... just doesn't look pretty"): T11 folds an answered approval into the track before
/// it, but one that opens the turn stayed a lone grey pill over the work that followed. Its answer is the first line of
/// that work's track: one turn, one track.
#[test]
fn f6_an_approval_that_opens_the_turn_is_the_first_line_of_its_track() {
    let ev = |label: &str| serde_json::json!({ "type": "step", "kind": "read", "label": label, "target": "", "status": "done" });
    let approval = serde_json::json!({ "type": "approval", "id": "ap1", "label": "Run a command?", "tool": "Bash", "input": { "command": "ls" } });
    for (pick, said) in [(1, "Always allowed"), (0, "Allowed")] {
        let mut items = built(true, &[approval.clone(), ev("Checked workspace")]);
        for i in items.iter_mut() {
            if let Item::PilotLine { question: Some(q), .. } = i {
                q.other = "".into();
                q.picked = Some(pick);
            }
        }
        super::real::fold_work(&mut items);
        let tracks: Vec<Vec<String>> = items.iter().filter_map(|i| match i {
            Item::Activity { steps, .. } => Some(steps.iter().map(|s| s.text.to_string()).collect()),
            _ => None,
        }).collect();
        assert_eq!(tracks.len(), 1, "one track: {items:?}");
        assert!(tracks[0][0].starts_with(said) && tracks[0].iter().any(|s| s == "Checked workspace"), "the answer opens the track: {tracks:?}");
        assert!(!items.iter().any(|i| matches!(i, Item::PilotLine { question: Some(_), .. })), "no lone pill: {items:?}");
    }
    // Control: an answer with no work after it stays where the person can see it.
    let mut lone = built(true, &[approval]);
    for i in lone.iter_mut() {
        if let Item::PilotLine { question: Some(q), .. } = i {
            q.other = "".into();
            q.picked = Some(1);
        }
    }
    super::real::fold_work(&mut lone);
    assert!(lone.iter().any(|i| matches!(i, Item::PilotLine { question: Some(_), .. })), "nothing to fold into: the decided mark stays");
}
