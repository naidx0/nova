//! The first sheet must still be usable when the host cannot start the team.
use super::tests::thing;
use crate::tests::Screen;
use nova_model::{AgentInfo, Rights, ThingId};
use stencil_ui::{Key, Modifiers};

fn draft() -> (Screen, ThingId) {
    let mut s = Screen::new();
    let folder = s.folder().join("not a repository");
    std::fs::create_dir_all(&folder).unwrap();
    let it = thing(&s);
    s.window.nova.act(|d| {
        let project = d.make_project(0, "Notes", Some(folder.to_string_lossy().into_owned()));
        d.choose_project(it, project);
    });
    s.until("the chosen folder", |s| s.window.nova.desk.can_team(it));
    (s, it)
}

fn open(s: &mut Screen, it: ThingId) {
    s.press(&format!("#plus-{it}"));
    s.choose("Work as a team");
    s.run(300.0);
}

fn set(s: &mut Screen, field: &str, text: &str) {
    s.press(field);
    s.instead(text);
    s.run(48.0);
}

#[test]
fn team_options_keep_the_actions_in_the_window() {
    let (mut s, it) = draft();
    open(&mut s, it);
    s.press("#team-limits");
    for (w, h) in [(860.0, 820.0), (1440.0, 900.0), (480.0, 760.0)] {
        s.window.ui.set_viewport(w, h, 2.0);
        s.run(400.0);
        for name in ["#team-goal", "#team-count", "#team-final", "#team-start"] {
            let [x, y, width, height] = s.seen(s.one(name));
            assert!(
                x >= 0.0 && y >= 0.0 && width > 0.0 && height > 0.0 && x + width <= w && y + height <= h,
                "{name} at {x},{y} size {width}x{height} in {w}x{h}"
            );
        }
    }
}

#[test]
fn team_options_explain_when_the_agent_has_no_plan_meter() {
    let (mut s, it) = draft();
    open(&mut s, it);
    s.press("#team-limits");
    s.run(350.0);
    assert_eq!(s.typed("#team-share"), "100");
    assert!(s.says(".team-form").contains("reported usage"));
}

#[test]
fn team_edits_survive_closing_the_sheet_to_change_an_agent_and_stay_on_one_tab() {
    let (mut s, it) = draft();
    s.types("My original draft");
    open(&mut s, it);
    set(&mut s, "#team-goal", "Faster first paint");
    set(&mut s, "#team-check", "measure");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    assert_eq!(s.window.nova.desk.paper(it).text, "My original draft");
    open(&mut s, it);
    assert_eq!(s.typed("#team-goal"), "Faster first paint");
    assert_eq!(s.typed("#team-check"), "measure");
    s.press("#team-start");
    s.until("the refusal", |s| !s.all(".team-refused").is_empty());
    assert!(s.window.nova.desk.paper(it).text.is_empty());
    s.press("#team-edit");
    s.run(300.0);
    assert_eq!(s.typed("#team-goal"), "Faster first paint");
    assert_eq!(s.typed("#team-check"), "measure");
}

#[test]
fn paused_teams_keep_their_own_fields_and_cancel_only_resets_one_tab() {
    let (mut s, a) = draft();
    let project = s.window.nova.desk.project_of(a).unwrap();
    let b = s.window.nova.act(|d| {
        let id = d.new_tab(nova_desk::Strip::Agent);
        d.choose_project(id, project);
        id
    });
    let tabs = [(a, "First goal", "measure a", "17"), (b, "Second goal", "measure b", "23")];
    for (id, goal, check, minutes) in tabs {
        s.window.nova.act_then_type(|d| d.go(nova_desk::View::New(id)));
        s.run(300.0);
        s.types("Chat draft");
        open(&mut s, id);
        set(&mut s, "#team-goal", goal);
        set(&mut s, "#team-check", check);
        s.press("#team-limits");
        set(&mut s, "#team-minutes", minutes);
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
    }
    for (id, goal, check, minutes) in tabs {
        s.window.nova.act_then_type(|d| d.go(nova_desk::View::New(id)));
        s.run(300.0);
        open(&mut s, id);
        assert_eq!(s.typed("#team-goal"), goal);
        assert_eq!(s.typed("#team-check"), check);
        assert_eq!(s.typed("#team-minutes"), minutes);
        s.press(".team-foot .act.bare:not(#team-limits)");
        s.run(300.0);
        open(&mut s, id);
        assert_eq!(s.typed("#team-goal"), "Chat draft");
        assert_eq!(s.typed("#team-check"), "");
        s.key(Key::Escape, Modifiers::default());
        s.run(300.0);
    }
}

#[test]
fn an_unrelated_chat_draft_does_not_replace_paused_edits_after_a_refusal() {
    let (mut s, it) = draft();
    open(&mut s, it);
    set(&mut s, "#team-goal", "Faster first paint");
    set(&mut s, "#team-check", "measure");
    s.press("#team-start");
    s.until("the refusal", |s| !s.all(".team-refused").is_empty());
    s.press("#team-edit");
    s.run(300.0);
    set(&mut s, "#team-check", "measure again");
    set(&mut s, "#team-target", "48");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.press(".box .field");
    s.types("Separate chat draft");
    s.press("#team-edit");
    s.run(300.0);
    assert_eq!(s.typed("#team-check"), "measure again");
    assert_eq!(s.typed("#team-target"), "48");
    assert_eq!(s.window.nova.desk.paper(it).text, "Separate chat draft");
}

#[test]
fn team_refusal_recovers_the_entire_check_without_turning_it_into_a_chat() {
    let (mut s, it) = draft();
    open(&mut s, it);
    s.press("#team-higher");
    s.press("#team-limits");
    s.run(300.0);
    let fields = [
        ("#team-goal", "Faster first paint"),
        ("#team-check", "measure"),
        ("#team-count", "2"),
        ("#team-tries", "7"),
        ("#team-target", "54"),
        ("#team-minutes", "31"),
        ("#team-patience", "4"),
        ("#team-protect", "model, checks"),
        ("#team-final", "verify"),
    ];
    for (field, value) in fields {
        set(&mut s, field, value);
    }
    s.press("#team-start");
    s.until("the rejected team can be edited", |s| !s.all(".team-refused").is_empty());
    assert!(s.window.nova.desk.paper(it).text.is_empty());
    assert!(s.window.nova.desk.thing(it).is_some_and(|it| it.swarm.is_none()));
    assert_eq!(s.window.nova.desk.team_start(it).unwrap().0.duration_ms, Some(31 * 60_000));
    for frame in ["gray", "black"] {
        s.window.nova.act(|d| _ = d.set("frame", frame));
        s.shots(&format!("team-refused-{frame}"), &[(860.0, 820.0), (1440.0, 900.0)], 350.0);
    }
    s.press("#team-edit");
    s.run(350.0);
    assert_eq!(s.all("#team-higher.on").len(), 1);
    for (field, value) in fields {
        assert_eq!(s.typed(field), value, "{field}");
    }
    s.key(Key::Escape, Modifiers::default());
    s.run(350.0);
    s.press("#team-dismiss");
    s.run(350.0);
    assert!(s.all(".team-refused").is_empty());
    assert!(s.window.nova.desk.paper(it).text.is_empty());
}

fn refresh(s: &mut Screen, agents: Vec<AgentInfo>) {
    use nova_desk::{HERE, Out};
    use nova_model::{Down, Get, Got, Up};
    // Send the project creation before substituting a reply for the agent list.
    s.frame();
    let desk = &mut s.window.nova.desk;
    desk.look_again();
    let pending = desk.take();
    assert!(!pending.iter().any(|out| matches!(out, Out::Say { up: Up::Do(_), .. })));
    let id = pending.into_iter().find_map(|out| match out {
        Out::Say { up: Up::Get { id, get: Get::Agents }, .. } => Some(id),
        _ => None,
    });
    s.window.nova.act(|d| d.hear(HERE, Down::Got { id: id.unwrap(), got: Ok(Got::Agents(agents)) }));
    s.run(200.0);
}

fn two_agents() -> (Screen, ThingId, AgentInfo, AgentInfo) {
    let (mut s, it) = draft();
    s.until("the current agent", |s| s.window.nova.desk.pick_of(it).is_some());
    let first = s.window.nova.desk.pick_of(it).unwrap();
    let mut current = s.window.nova.desk.agents(it).unwrap().iter().find(|a| a.name == first.agent).unwrap().clone();
    current.can.holds_asks = true;
    let other = AgentInfo {
        name: "acp-birch".into(),
        label: "Birch".into(),
        version: Some("1".into()),
        signed_in: Some(true),
        ..AgentInfo::default()
    };
    s.window.nova.act(|d| d.pick(it, first));
    refresh(&mut s, vec![current.clone(), other.clone()]);
    assert_eq!(s.window.nova.desk.rights_at(0), Some(Rights::All));
    (s, it, current, other)
}

#[test]
fn a_missing_current_agent_cannot_start_a_team_after_a_refresh() {
    let (mut s, it, mut current, other) = two_agents();
    open(&mut s, it);
    set(&mut s, "#team-goal", "Make startup faster");
    set(&mut s, "#team-check", "measure");
    current.version = None;
    refresh(&mut s, vec![current.clone(), other]);
    assert_eq!(s.window.nova.desk.pick_of(it).unwrap().agent, current.name);
    s.press("#team-start");
    s.run(300.0);
    assert!(s.window.nova.desk.team_start(it).is_none() && s.window.nova.desk.thing(it).is_none());
    assert!(!s.says(".team-error").is_empty());
    assert_eq!(s.typed("#team-check"), "measure");
}

#[test]
fn the_current_agent_must_support_the_session_too() {
    let (mut s, it, mut current, mut other) = two_agents();
    s.window.nova.act(|d| d.let_here(it, Rights::Asks));
    open(&mut s, it);
    set(&mut s, "#team-goal", "Make startup faster");
    set(&mut s, "#team-check", "measure");
    current.can.holds_asks = false;
    other.can.holds_asks = true;
    refresh(&mut s, vec![current, other]);
    assert!(s.window.nova.desk.held_back(it).is_some());
    s.press("#team-start");
    s.run(300.0);
    assert!(s.window.nova.desk.team_start(it).is_none() && s.window.nova.desk.thing(it).is_none());
    assert!(!s.says(".team-error").is_empty());
    assert_eq!(s.typed("#team-check"), "measure");
}

#[test]
fn team_choices_obey_the_session_even_when_the_computer_allows_everything() {
    let (mut s, it, _, _) = two_agents();
    s.window.nova.act(|d| d.let_here(it, Rights::Asks));
    open(&mut s, it);
    assert!(s.all("#team-agents").is_empty(), "Birch cannot ask first");
    s.key(Key::Escape, Modifiers::default());
    s.run(300.0);
    s.window.nova.act(|d| d.let_here(it, Rights::All));
    open(&mut s, it);
    s.press("#team-agents");
    s.run(250.0);
    assert!(s.says(".team-choice").contains("Birch"));
    s.window.nova.act(|d| d.let_here(it, Rights::Asks));
    s.run(150.0);
    assert_eq!(s.all("#team-agents-done").len(), 1);
    assert!(s.all(".team-choice").is_empty(), "the open chooser must follow a stricter session");
    s.window.nova.act(|d| d.let_here(it, Rights::All));
    s.run(150.0);
    assert!(s.says(".team-choice").contains("Birch"));
}

#[test]
fn retry_offers_agents_for_the_permission_reset_it_will_send_again() {
    use nova_desk::{HERE, Out};
    use nova_model::{Act, Down, No, NoCode, Outcome, Up};
    let (mut s, it, current, other) = two_agents();
    s.window.nova.act(|d| d.let_here(it, Rights::Asks));
    open(&mut s, it);
    set(&mut s, "#team-goal", "Make startup faster");
    set(&mut s, "#team-check", "measure");
    s.press("#team-start");
    s.until("the refusal", |s| !s.all(".team-refused").is_empty());
    refresh(&mut s, vec![current, other]);
    let desk = &mut s.window.nova.desk;
    assert_eq!(desk.rights_of(it), Some(Rights::Asks));
    assert!(!desk.team_agents(it).any(|a| a.name == "acp-birch"));
    desk.let_here(it, Rights::All);
    let id = desk.take().into_iter().find_map(|out| match out {
        Out::Say { up: Up::Do(it), .. } if matches!(it.act, Act::RightsHere { rights: None, .. }) => Some(it.id),
        _ => None,
    });
    let outcome = Outcome::No(No { code: NoCode::Invalid, words: "Try again".into() });
    s.window.nova.act(|d| d.hear(HERE, Down::Done { id: id.unwrap(), outcome }));
    s.run(200.0);
    assert_eq!(s.window.nova.desk.rights_of(it), Some(Rights::Asks));
    s.press("#team-edit");
    s.run(300.0);
    s.press("#team-agents");
    s.run(250.0);
    assert!(s.says(".team-choice").contains("Birch"));
}

#[test]
fn a_chosen_agent_must_still_support_the_session_at_start() {
    let (mut s, it, _, _) = two_agents();
    open(&mut s, it);
    set(&mut s, "#team-goal", "Make startup faster");
    set(&mut s, "#team-check", "measure");
    s.press("#team-agents");
    s.run(250.0);
    s.press(".team-choice");
    s.run(120.0);
    s.press("#team-agents-done");
    s.run(250.0);
    s.window.nova.act(|d| d.let_here(it, Rights::Asks));
    s.press("#team-start");
    s.run(300.0);
    assert!(s.window.nova.desk.team_start(it).is_none() && s.window.nova.desk.thing(it).is_none());
    assert!(!s.says(".team-error").is_empty());
    s.press("#team-agents");
    s.run(250.0);
    assert!(s.says(".team-choice[aria-pressed='true']").contains("Unavailable"));
    s.press(".team-choice");
    s.until("the unavailable agent is removed", |s| s.all(".team-choice").is_empty());
    s.press("#team-agents-done");
    s.run(250.0);
    assert_eq!(s.typed("#team-check"), "measure");
    assert!(s.window.nova.desk.can_team(it));
    assert_eq!(s.window.nova.desk.rights_of(it), Some(Rights::Asks));
    s.press("#team-start");
    let desk = &s.window.nova.desk;
    assert!(
        desk.team_start(it).is_some(),
        "front {:?}, session {}, sheet {}, error {}",
        desk.front(),
        desk.thing(it).is_some(),
        s.all("#team-check").len(),
        s.all(".team-error").len()
    );
    s.until("the remaining agent gets as far as the host", |s| !s.all(".team-refused").is_empty());
    assert!(s.window.nova.desk.team_start(it).unwrap().0.picks.iter().all(|p| p.agent != "acp-birch"));
}

fn maple(s: &mut Screen, it: ThingId) -> String {
    use crate::tests::{ACP_PROTOCOL, saved_acp};
    use nova_model::{AcpCommand, AskAcp};
    s.window.nova.act(|d| {
        d.ask_acp(AskAcp::Add(AcpCommand {
            label: "Maple".into(),
            command: saved_acp::command(ACP_PROTOCOL, "already"),
        }));
    });
    let added = |s: &Screen| {
        s.window.nova.desk.agents(it)?.iter().find(|a| a.label == "Maple" && a.usable()).map(|a| a.name.clone())
    };
    s.until("Maple is available on this computer", |s| added(s).is_some());
    s.window.nova.act(|d| d.close_acp());
    added(s).unwrap()
}

fn choose_maple(s: &mut Screen) {
    s.press("#team-agents");
    s.run(240.0);
    let rows = s.each(".team-choice");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0].contains("Maple"), "{rows:?}");
    s.press(".team-choice");
    s.run(120.0);
    assert_eq!(s.all(".team-choice[aria-pressed=\"true\"]").len(), 1);
    for frame in ["gray", "black"] {
        s.window.nova.act(|d| _ = d.set("frame", frame));
        s.shots(&format!("team-agents-{frame}"), &[(480.0, 860.0), (1060.0, 900.0)], 300.0);
    }
    s.press("#team-agents-done");
    s.run(250.0);
}

#[test]
fn a_saved_acp_agent_and_the_current_agent_work_on_the_same_goal() {
    let (mut s, it, _) = super::team_tests::shop("hold\n---\nhold");
    let first = s.window.nova.desk.pick_of(it).unwrap();
    let other = maple(&mut s, it);
    assert_ne!(first.agent, other);
    open(&mut s, it);
    set(&mut s, "#team-goal", "Open a project faster");
    set(&mut s, "#team-check", if cfg!(windows) { "type speed.txt" } else { "cat speed.txt" });
    set(&mut s, "#team-count", "2");
    choose_maple(&mut s);
    assert_eq!(s.typed("#team-goal"), "Open a project faster");
    assert_eq!(s.typed("#team-count"), "2");
    s.press("#team-start");
    s.until("both team members", |s| s.all(".team-member").len() == 2);
    let desk = &s.window.nova.desk;
    let board = desk.thing(it).unwrap().swarm.as_deref().unwrap();
    let agents: Vec<_> = board
        .members
        .iter()
        .map(|worker| {
            let row = desk.thing(*worker).unwrap();
            assert_eq!(row.from, Some(it));
            let nova_model::Kind::Thread { pick: Some(pick) } = &row.kind else { panic!("worker identity") };
            pick.agent.clone()
        })
        .collect();
    assert_eq!(agents, [first.agent, other]);
    s.until("active stop", |s| s.all(".send.stops").len() == 1);
    s.press(".send.stops");
    s.until("the team stops", |s| s.window.nova.desk.thing(it).unwrap().swarm.as_ref().is_some_and(|b| !b.active()));
}

#[test]
fn a_team_keeps_the_selected_agent_after_refusal_and_never_increases_the_number_requested() {
    let (mut s, it) = draft();
    let other = maple(&mut s, it);
    open(&mut s, it);
    set(&mut s, "#team-goal", "Start faster");
    set(&mut s, "#team-check", "measure");
    choose_maple(&mut s);
    set(&mut s, "#team-count", "1");
    s.press("#team-start");
    s.run(300.0);
    assert_eq!(s.all(".team-error").len(), 1);
    assert!(s.window.nova.desk.team_start(it).is_none());
    set(&mut s, "#team-count", "2");
    s.press("#team-start");
    s.until("a project is needed", |s| !s.all(".team-refused").is_empty());
    let goal = s.window.nova.desk.team_start(it).unwrap().0;
    assert_eq!(goal.picks.len(), 2);
    assert_eq!(goal.picks[1].agent, other);
    s.press("#team-edit");
    s.run(300.0);
    s.press("#team-agents");
    s.run(300.0);
    assert!(s.says(".team-choice[aria-pressed=\"true\"]").contains("Maple"));
    s.press(".team-choice");
    s.press("#team-agents-done");
    s.run(300.0);
    s.press("#team-start");
    s.until("the same refusal", |s| !s.all(".team-refused").is_empty());
    assert!(s.window.nova.desk.team_start(it).unwrap().0.picks.iter().all(|p| p.agent != other));
}
