use super::*;
use crate::HERE;
use nova_model::{AcpCommand, AgentInfo, Down, Host, HostId, ModelInfo, PROTOCOL, StartId, ThingId, Up};

fn connect(d: &mut Desk, road: &str) {
    d.link(road);
    let host = Host { id: HostId::new(), name: road.into(), system: "test".into(), laptop: false, version: "1".into() };
    d.hear(road, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: ThingId::new() });
}

fn question(d: &mut Desk, expected: Get) -> u64 {
    d.take()
        .into_iter()
        .find_map(|out| match out {
            Out::Say { road, up: Up::Get { id, get } } if get == expected && road == HERE => Some(id),
            _ => None,
        })
        .expect("asked the computer here")
}

#[test]
fn a_command_from_the_list_reaches_an_open_picker_and_old_answers_cannot_undo_it() {
    let mut d = Desk::open([], 1_750_000_000_000, [4; 16]);
    connect(&mut d, HERE);
    let stale = question(&mut d, Get::Agents);
    let thing = ThingId::new();
    d.choose_model(thing);
    d.find_model("maple");
    d.ask_acp(AskAcp::List);
    let list = question(&mut d, Get::Acp(AskAcp::List));
    let offer = AcpCommand { label: "Maple".into(), command: "maple-acp".into() };
    d.hear(HERE, Down::Got { id: list, got: Ok(Got::AcpList(vec![offer.clone()])) });
    assert_eq!(d.acp_choices, [offer.clone()]);
    d.ask_acp(AskAcp::Add(d.acp_choices[0].clone()));
    let change = question(&mut d, Get::Acp(AskAcp::Add(offer)));
    let name = "acp-123".to_owned();
    d.hear(HERE, Down::Got { id: change, got: Ok(Got::AcpChanged(name.clone())) });
    let id = question(&mut d, Get::Agents);
    let it = AgentInfo {
        name: name.clone(),
        label: "Maple".into(),
        version: Some("1".into()),
        signed_in: Some(true),
        models: vec![ModelInfo { id: "small".into(), label: "Small".into(), efforts: vec![], usual: None, is: None }],
        ..AgentInfo::default()
    };
    d.hear(HERE, Down::Got { id, got: Ok(Got::Agents(vec![it])) });
    d.hear(HERE, Down::Got { id: stale, got: Ok(Got::Agents(vec![])) });
    let pick = d.choosing().expect("picker is still open");
    assert_eq!(pick.find, "maple");
    assert_eq!(pick.shown(), [0]);
    d.take_model(0);
    let chosen = d.pick_of(thing).expect("selected");
    assert_eq!((&chosen.agent, chosen.model.as_deref()), (&name, Some("small")));
    d.begin_with(0, &name);
    assert_eq!(d.begins_with(0), Some(&*name));
    d.ask_acp(AskAcp::Remove(name.clone()));
    let id = question(&mut d, Get::Acp(AskAcp::Remove(name.clone())));
    d.hear(HERE, Down::Got { id, got: Ok(Got::AcpChanged(name)) });
    let id = question(&mut d, Get::Agents);
    d.hear(HERE, Down::Got { id, got: Ok(Got::Agents(vec![])) });
    assert_eq!(d.begins_with(0), None);
    assert!(d.choosing().expect("picker").shown().is_empty());
}

#[test]
fn an_agent_command_never_moves_to_another_computer_or_a_saved_draft() {
    let mut d = Desk::open([], 1_750_000_000_000, [3; 16]);
    connect(&mut d, "there");
    let add = AskAcp::Add(AcpCommand { label: "Alder".into(), command: "alder --stdio".into() });
    d.ask_acp(add.clone());
    assert!(matches!(d.acp, AcpState::Failed(_)));
    assert!(!d.take().iter().any(|out| matches!(out, Out::Say { up: Up::Get { get: Get::Acp(_), .. }, .. })));
    connect(&mut d, HERE);
    d.take();
    d.ask_acp(add.clone());
    d.ask_acp(add);
    let mut runs = vec![];
    for out in d.take() {
        match out {
            Out::Say { road, up: Up::Get { id, get: Get::Acp(_), .. } } => {
                assert_eq!(road, HERE);
                runs.push(id);
            }
            Out::Keep { bytes: Some(bytes), .. } => assert!(!String::from_utf8_lossy(&bytes).contains("alder --stdio")),
            _ => {}
        }
    }
    assert_eq!(runs.len(), 1);
    d.link(HERE);
    assert!(matches!(d.acp, AcpState::Failed(_)));
    d.hear(HERE, Down::Got { id: runs[0], got: Ok(Got::AcpChanged("old".into())) });
    assert!(matches!(d.acp, AcpState::Failed(_)));
}

#[test]
fn only_the_computer_with_the_saved_command_gets_its_permissions() {
    use nova_model::{Kind, Rights, Row, Thing, WorkspaceId};
    let mut d = Desk::open([], 1_750_000_000_000, [5; 16]);
    for road in [HERE, "there"] {
        connect(&mut d, road);
        let id = d.hosts.last().unwrap().nova.unwrap();
        let it = Thing::new(id, WorkspaceId(id.0), Kind::Thread { pick: None }, "Nova".into(), d.now());
        d.hear(road, Down::Rows { rev: 1, rows: vec![Row::Thing(it)], anew: true });
    }
    let id = question(&mut d, Get::Agents);
    let agent = AgentInfo { name: "acp-maple".into(), label: "Maple".into(), ..AgentInfo::default() };
    d.hear(HERE, Down::Got { id, got: Ok(Got::Agents(vec![agent])) });
    let home = d.hosts[0].nova.unwrap();
    assert_eq!(d.own_novas().count(), 2);
    assert_eq!(d.let_agent("acp-maple", Some(Rights::Asks)), [(home, None)]);
    assert_eq!(d.let_agent("codex", Some(Rights::Asks)).len(), 2);
}

#[test]
fn an_incompatible_program_loses_its_cached_models_but_a_slow_one_can_still_answer() {
    let mut d = Desk::open([], 1_750_000_000_000, [8; 16]);
    connect(&mut d, HERE);
    let good = AgentInfo {
        name: "acp-maple".into(),
        label: "Maple".into(),
        version: Some("1".into()),
        signed_in: Some(true),
        models: vec![ModelInfo { id: "small".into(), label: "Small".into(), efforts: vec![], usual: None, is: None }],
        ..AgentInfo::default()
    };
    let id = question(&mut d, Get::Agents);
    d.hear(HERE, Down::Got { id, got: Ok(Got::Agents(vec![good.clone()])) });
    let waiting = AgentInfo {
        name: good.name.clone(),
        label: good.label.clone(),
        version: Some(String::new()),
        says_who: true,
        ..AgentInfo::default()
    };
    for incompatible in [false, true] {
        d.look_again();
        let id = question(&mut d, Get::Agents);
        let mut reply = serde_json::to_value(&waiting).unwrap();
        reply["incompatible"] = incompatible.into();
        let it = serde_json::from_value(reply).unwrap();
        d.hear(HERE, Down::Got { id, got: Ok(Got::Agents(vec![it])) });
        let agents = d.agents_at(0).unwrap();
        let models = crate::models::models(agents);
        if incompatible {
            assert_eq!(agents[0].signed_in, None);
            assert!(!agents[0].silent());
            assert!(matches!(nova_model::health::first(agents), nova_model::health::First::Nobody));
            assert!(agents[0].models.is_empty());
            assert!(models.iter().all(|m| !m.signed_in && m.id.is_none()));
        } else {
            assert_eq!(agents, std::slice::from_ref(&good));
            assert_eq!(models[0].id.as_deref(), Some("small"));
            assert!(models[0].signed_in);
        }
    }
}

#[test]
fn settings_and_the_picker_agree_when_a_command_no_longer_answers_in_acp() {
    let mut d = Desk::open([], 1_750_000_000_000, [9; 16]);
    connect(&mut d, HERE);
    let fig = AgentInfo {
        name: "fig".into(),
        label: "Fig".into(),
        version: Some("1".into()),
        signed_in: Some(true),
        ..AgentInfo::default()
    };
    let maple = serde_json::from_value(serde_json::json!({
        "name": "acp-maple", "label": "Maple", "version": "", "signed_in": null,
        "models": [], "can": fig.can, "says_who": true, "incompatible": true
    }))
    .unwrap();
    let id = question(&mut d, Get::Agents);
    d.hear(HERE, Down::Got { id, got: Ok(Got::Agents(vec![fig, maple])) });
    let key = crate::settings::BEGINS;
    let defaults = d.setting(key).unwrap();
    assert_eq!(defaults.all, [("Fig".into(), "Fig".into())]);
    assert!(!d.set(key, "Maple"));
    assert!(!d.set(key, "mapl"));
    assert!(d.set(key, "Fig"));
    let thing = ThingId::new();
    d.choose_model(thing);
    let picker = d.choosing().unwrap();
    assert!(picker.providers[0].usable);
    assert!(!picker.providers[1].usable);
    assert!(picker.providers[1].says.contains("ACP"));
    assert_eq!(picker.shown(), [0]);
}

#[test]
fn the_latest_list_decides_if_a_saved_default_still_exists() {
    for (lost, removed) in [(true, true), (false, true), (true, false)] {
        let mut d = Desk::open([], 1_750_000_000_000, [7; 16]);
        connect(&mut d, HERE);
        let it = |name: &str| AgentInfo {
            name: name.into(),
            label: name.into(),
            version: Some("1".into()),
            signed_in: Some(true),
            ..AgentInfo::default()
        };
        let mut all = vec![it("fig"), it("acp-maple")];
        let id = question(&mut d, Get::Agents);
        d.hear(HERE, Down::Got { id, got: Ok(Got::Agents(all.clone())) });
        d.begin_with(0, "acp-maple");
        assert_eq!(d.begins_with(0), Some("acp-maple"));
        if lost {
            let ask = AskAcp::Remove("acp-maple".into());
            d.ask_acp(ask.clone());
            question(&mut d, Get::Acp(ask));
            d.hear(HERE, Down::Bye { words: "gone".into() });
            reconnect(&mut d);
        } else {
            // A second window removed it.
            d.look_again();
        }
        if removed {
            all.pop();
        }
        let id = question(&mut d, Get::Agents);
        d.hear(HERE, Down::Got { id, got: Ok(Got::Agents(all)) });
        let expected = if removed { "fig" } else { "acp-maple" };
        assert_eq!(d.begins_with(0), Some(expected));
        assert_eq!(d.pick_of(ThingId::new()).unwrap().agent, expected);
    }
}

fn reconnect(d: &mut Desk) {
    let before = &d.hosts[0];
    let host =
        Host { id: before.id.unwrap(), name: HERE.into(), system: "test".into(), laptop: false, version: "1".into() };
    d.hear(HERE, Down::Welcome { protocol: PROTOCOL, host, start: StartId::new(), nova: before.nova.unwrap() });
}

#[test]
fn a_reconnection_checks_what_was_saved_instead_of_repeating_add() {
    let mut d = Desk::open([], 1_750_000_000_000, [6; 16]);
    connect(&mut d, HERE);
    d.take();
    let ask = AskAcp::Add(AcpCommand { label: "Maple".into(), command: "maple-acp".into() });
    d.ask_acp(ask.clone());
    let sent = question(&mut d, Get::Acp(ask));
    d.hear(HERE, Down::Bye { words: "gone".into() });
    assert!(matches!(d.acp, AcpState::Failed(_)));
    reconnect(&mut d);
    question(&mut d, Get::Agents);
    d.hear(HERE, Down::Got { id: sent, got: Ok(Got::AcpChanged("acp-old".into())) });
    assert!(matches!(d.acp, AcpState::Failed(_)));
}
