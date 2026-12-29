#![allow(clippy::unwrap_used)]
use super::*;
use nova_store::Store;

#[test]
fn swarm_board_three_neighbours_and_one_winner_at_thirty() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut store = Store::open(&temp.path().join("nova.db"))?;
    for count in [1, 2, 4, 5, 30] {
        let mut swarm = Swarm {
            words: "Faster".into(),
            target: None,
            patience: 6,
            stale: 0,
            reason: None,
            members: (0..count).map(|_| ThingId::new()).collect(),
            attempts: 10,
            tried: 1,
            share: 10,
            lower: true,
            until: 100,
            best: None,
            pending: None,
            final_requested: false,
            final_score: None,
            state: State::Working,
        };
        let last = swarm.members[count - 1];
        swarm.best = Some(Attempt { who: last, number: 1, tree: "tree".into(), score: Some(7.), base: 0 });
        for (seat, who) in swarm.members.iter().enumerate() {
            let seen: Vec<_> = swarm.neighbours(*who).collect();
            assert_eq!(seen.len(), (count - 1).min(3));
            assert!(seen.iter().enumerate().all(|(n, id)| *id == swarm.members[(seat + n + 1) % count]));
        }
        assert_eq!(swarm.neighbours(ThingId::new()).count(), 0);
        store.write(Keep::Soon, |w| {
            let space = nova_model::WorkspaceId::new();
            for (i, who) in swarm.members.iter().enumerate() {
                let mut it = Thing::new(*who, space, Kind::Thread { pick: None }, "Agent".into(), w.now);
                it.lane = Some(Box::default());
                it.part = Some(format!("Part {i}"));
                w.put_thing(it)?;
            }
            let read = view(w, ThingId::new(), &swarm, swarm.members[0], None)?;
            let value: Value = serde_json::from_str(read.lines().nth(1).unwrap()).unwrap();
            assert_eq!(value["best"]["score"], 7.);
            assert_eq!(value["members"].as_array().unwrap().len(), count.min(4));
            assert!(read.len() < 1024);
            if count > 4 {
                assert!(!read.contains("Part 4"));
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn swarm_board_parts_and_claims_exclude_only_live_owners() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let at = folder.path().join("nova.db");
    let mut store = Store::open(&at)?;
    let (root, a, b) = (ThingId::new(), ThingId::new(), ThingId::new());
    let kind = Kind::Thread { pick: None };
    let workspace = nova_model::WorkspaceId::new();
    let part = || Action::Part { part: "io".into(), how: "defer".into() };
    let claim = || Action::Claim { claim: "one read".into() };
    store.write(Keep::Disk, |w| {
        w.put_thing(Thing::new(root, workspace, kind.clone(), "Goal".into(), w.now))?;
        for id in [a, b] {
            let mut it = Thing::new(id, workspace, kind.clone(), "Worker".into(), w.now);
            it.from = Some(root);
            it.lane = Some(Box::default());
            it.mark = Mark::Working { work: Work::Think };
            w.put_thing(it)?;
        }
        post(w, root, a, ItemId::new(), part())?;
        post(w, root, a, ItemId::new(), claim())?;
        Ok(())
    })?;
    drop(store);
    let mut store = Store::open(&at)?;
    store.write(Keep::Disk, |w| {
        assert!(post(w, root, b, ItemId::new(), Action::Part { part: "IO".into(), how: "cache".into() }).is_err());
        assert!(post(w, root, b, ItemId::new(), claim()).is_err());
        let now = w.now;
        w.change_thing(a, |it| it.lane.as_mut().unwrap().claim.as_mut().unwrap().until = now)?;
        post(w, root, b, ItemId::new(), claim())?;
        let active = |id| w.thing(id).unwrap().unwrap().lane.unwrap().claim;
        assert!(active(a).is_none(), "a remote window still sees a second owner");
        assert_eq!(active(b).unwrap().idea, "one read");
        w.change_thing(a, |it| it.mark = Mark::Stopped)?;
        post(w, root, b, ItemId::new(), part())?;
        assert_eq!(w.last(root)?, 4);
        Ok(())
    })?;
    Ok(())
}

#[test]
fn swarm_board_requires_one_action_and_never_accepts_a_score() {
    for bad in [
        r#"{"part":"a"}"#,
        r#"{"finding":"great"}"#,
        r#"{"finding":"1\n2"}"#,
        r#"{"claim":"a","take":2}"#,
        r#"{"attempt":true,"score":1}"#,
        r#"{"attempt":false}"#,
    ] {
        assert!(action(serde_json::from_str(bad).unwrap()).is_err(), "{bad}");
    }
    assert!(matches!(action(json!({"part":" IO  path ","how":"wait"})),Ok(Action::Part{part,..}) if part=="IO path"));
    assert!(action(serde_json::json!({"finding":"slower by 1%"})).is_ok());
    assert!(action(serde_json::json!({})).is_ok());
}

fn checking(w: &mut Write) -> Result<(ThingId, ThingId)> {
    let (root, who) = (ThingId::new(), ThingId::new());
    let space = nova_model::WorkspaceId::new();
    let thread = |id, now| Thing::new(id, space, Kind::Thread { pick: None }, "Try".into(), now);
    let mut parent = thread(root, w.now);
    parent.swarm = Some(Box::new(Swarm {
        words: "Faster".into(),
        target: None,
        patience: 6,
        stale: 0,
        reason: None,
        members: vec![who],
        attempts: 3,
        tried: 1,
        share: 5,
        lower: true,
        until: w.now + 60_000,
        best: None,
        pending: Some(Attempt { number: 1, who, base: 0, tree: String::new(), score: None }),
        final_requested: false,
        final_score: None,
        state: State::Working,
    }));
    w.put_thing(parent)?;
    let mut worker = thread(who, w.now);
    worker.from = Some(root);
    worker.lane = Some(Box::default());
    w.put_thing(worker)?;
    Ok((root, who))
}

#[test]
fn swarm_board_workers_lose_their_services_at_the_limit_even_before_the_watcher_runs() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut store = Store::open(&temp.path().join("nova.db"))?;
    store.write(Keep::Disk, |w| {
        let (root, who) = checking(w)?;
        w.change_thing(who, |it| {
            it.mark = Mark::Working { work: Work::Think };
            it.copy = Some(Box::new(nova_model::Copied { is: Copying::There, ..Default::default() }));
        })?;
        assert!(crate::servers::service_owner(w, who).is_ok());
        let now = w.now;
        for (attempts, until) in [(1, now + 60_000), (3, now)] {
            w.change_thing(root, |it| {
                let b = it.swarm.as_mut().unwrap();
                b.attempts = attempts;
                b.until = until;
            })?;
            assert!(crate::servers::service_owner(w, who).is_err(), "{attempts} attempts, deadline {until}");
        }
        Ok(())
    })?;
    Ok(())
}

#[test]
fn swarm_board_a_new_claim_survives_completion_of_the_previous_attempt() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut store = Store::open(&temp.path().join("nova.db"))?;
    store.write(Keep::Disk, |w| {
        let (root, who) = checking(w)?;
        post(w, root, who, ItemId::new(), Action::Claim { claim: "second approach".into() })?;
        complete(w, root, Ok(("tree".into(), 25.)))?;
        let claim = w.thing(who)?.unwrap().lane.unwrap().claim.unwrap();
        assert_eq!(claim.idea, "second approach");
        Ok(())
    })?;
    Ok(())
}

fn started_rules(until: Ms, share: u32) -> Rules {
    let goal = SwarmGoal {
        workspace: None,
        words: "Faster".into(),
        picks: vec![],
        command: "echo 5".into(),
        files: vec![],
        lower: true,
        attempts: 3,
        until,
        duration_ms: None,
        share,
        final_command: None,
        target: None,
        patience: 6,
    };
    Rules {
        goal,
        started: true,
        base: "tree".into(),
        check: String::new(),
        plans: BTreeMap::new(),
        limited: false,
        calls: vec![],
    }
}

#[test]
fn swarm_board_services_recheck_plan_usage_after_opening() -> Result<()> {
    use crate::servers::service_owner;
    use nova_model::health::{Span, Used};

    let temp = tempfile::tempdir()?;
    let mut store = Store::open(&temp.path().join("nova.db"))?;
    for share in [5, 100] {
        store.write(Keep::Disk, |w| {
            let (root, who) = checking(w)?;
            let other = ThingId::new();
            w.change_thing(root, |it| {
                let board = it.swarm.as_mut().unwrap();
                board.members.push(other);
                board.share = share;
            })?;
            let until = w.now + 60_000;
            let usage = |agent: &str, percent| Used {
                agent: agent.into(),
                at: until - 60_000,
                spans: vec![Span { minutes: Some(10080), model: String::new(), percent, until: Some(until) }],
                ..Used::default()
            };
            let mut terms = started_rules(until, share);
            let mut worker = w.thing(who)?.unwrap();
            worker.mark = Mark::Working { work: Work::Think };
            worker.copy = Some(Box::new(Copied { is: Copying::There, ..Default::default() }));
            for (id, agent) in [(who, "first"), (other, "second")] {
                worker.id = id;
                w.put_thing(worker.clone())?;
                w.set_turn(
                    id,
                    Some(&nova_store::Turn { run: nova_model::RunId::new(), agent: agent.into(), at: w.now }),
                )?;
                w.keep(health::USED, health::key("plan", agent), Some(&usage(agent, 10)))?;
                assert!(!charge(w, &mut terms, agent)?);
            }
            w.keep(RULES, root.0, Some(&terms))?;
            service_owner(w, who)?;

            // Dispatch and renewal both check the owner again after waiting for the service.
            for (percent, allowed) in
                [(Some(14), true), (Some(15), share == 100), (None, share == 100), (Some(100), false)]
            {
                w.keep(health::USED, health::key("plan", "first"), percent.map(|p| usage("first", p)).as_ref())?;
                let result = service_owner(w, who);
                if allowed {
                    result?;
                } else {
                    assert!(
                        matches!(result, Err(nova_store::Error::No(no)) if no.code == NoCode::Forbidden),
                        "{percent:?} with share {share}"
                    );
                }
                service_owner(w, other)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn swarm_board_a_last_usage_report_counts_before_the_watcher_runs() -> Result<()> {
    use nova_model::health::{Span, Used};
    let temp = tempfile::tempdir()?;
    let mut store = Store::open(&temp.path().join("nova.db"))?;
    store.write(Keep::Disk, |w| {
        let (root, who) = checking(w)?;
        complete(w, root, Ok(("tree".into(), 25.)))?;
        let until = w.now + 60_000;
        let mut rules = started_rules(until, 5);
        let usage = |percent| Used {
            agent: "test".into(),
            at: until - 60_000,
            spans: vec![Span { minutes: Some(10080), model: String::new(), percent, until: Some(until) }],
            ..Used::default()
        };
        let key = health::key("plan", "test");
        w.keep(health::USED, key, Some(&usage(10)))?;
        assert!(!charge(w, &mut rules, "test")?);
        w.keep(RULES, root.0, Some(&rules))?;
        w.keep(health::USED, key, Some(&usage(15)))?;
        again(w, root, who, "test", false)?;
        assert_eq!(super::rules(w, root)?.plans["test"].used, 5);
        assert!(w.unfinished(who)?.is_empty());
        Ok(())
    })?;
    Ok(())
}

#[test]
fn swarm_board_the_first_report_after_a_plan_reset_is_spent_in_full() -> Result<()> {
    use nova_model::health::{Span, Used};
    let temp = tempfile::tempdir()?;
    let mut store = Store::open(&temp.path().join("nova.db"))?;
    store.write(Keep::Disk, |w| {
        let (root, who) = checking(w)?;
        complete(w, root, Ok(("tree".into(), 25.)))?;
        let mut terms: Rules = serde_json::from_value(json!({
            "goal":{"words":"Faster","picks":[],"command":"echo 5","files":[],"lower":true,"attempts":3,
                    "until": w.now + 60_000,"share":5},
            "started":true,"base":"tree","check":"","plans":{},"calls":[]
        }))
        .unwrap();
        let key = health::key("plan", "test");
        let usage = |percent, at, until| Used {
            agent: "test".into(),
            at,
            spans: vec![Span { minutes: Some(10080), model: String::new(), percent, until: Some(until) }],
            ..Used::default()
        };
        let reset = w.now + 500;
        w.keep(health::USED, key, Some(&usage(2, w.now, reset)))?;
        assert!(!charge(w, &mut terms, "test")?);
        assert_eq!(terms.plans["test"].used, 0);
        w.keep(RULES, root.0, Some(&terms))?;
        w.now = reset + 1;
        w.keep(health::USED, key, Some(&usage(6, w.now, w.now + 604_800_000)))?;
        again(w, root, who, "test", false)?;
        let mut terms = rules(w, root)?;
        assert_eq!(terms.plans["test"].used, 6);
        assert!(terms.limited && w.unfinished(who)?.is_empty());
        assert!(charge(w, &mut terms, "test")?);
        assert_eq!(terms.plans["test"].used, 6, "never count a repeated reading twice");
        Ok(())
    })?;
    Ok(())
}

#[tokio::test]
async fn swarm_board_a_number_must_not_be_the_tail_of_a_longer_line() {
    let folder = tempfile::tempdir().unwrap();
    let python = if cfg!(windows) { "python" } else { "python3" };
    for (last, expected) in [("print('missing'+' '*5000+'0')", None), ("print('log'*5000);print(0)", Some(0.0))] {
        let command = format!(r#"{python} -I -S -B -c "{last}""#);
        let (output, code) = turn::measure(&command, folder.path()).await;
        assert_eq!(code, Some(0), "{output}");
        assert_eq!(goals::number(&output, code), expected, "{last}");
    }
}

#[test]
fn swarm_board_a_workspace_invitation_during_the_first_check_does_not_include_private_workers() -> Result<()> {
    use nova_model::{
        PersonId, Workspace, WorkspaceId,
        rooms::{DoRoom, May, See},
    };
    let temp = tempfile::tempdir()?;
    let mut store = Store::open(&temp.path().join("nova.db"))?;
    store.write(Keep::Disk, |w| {
        let space = WorkspaceId::new();
        let (root, first, worker, regular, nova) =
            (ThingId::new(), ThingId::new(), ThingId::new(), ThingId::new(), ThingId::new());
        let make = |id| Thing::new(id, space, Kind::Thread { pick: None }, "Session".into(), 1);
        w.put_workspace(Workspace::new(space, "Shop".into(), None, w.now))?;
        w.put_thing(make(first))?;
        w.put_thing(make(root))?;
        let invite = |w: &mut Write| {
            let guest = PersonId::new();
            rooms::perform(
                w,
                &DoRoom::Invite { thing: first, workspace: true, guest, may: May::Read, see: See::FromNow },
                nova,
            )?;
            Ok::<_, nova_store::Error>(guest)
        };
        let during = invite(w)?;
        let mut child = make(worker);
        // A real worker already has its agent before the first instruction is queued.
        child.kind = Kind::Thread { pick: Some(nova_model::Pick { agent: "test".into(), model: None, effort: None }) };
        child.from = Some(root);
        child.lane = Some(Box::default());
        w.put_thing(child)?;
        rooms::placed(w, worker, Some(space))?;
        acts::next(w, worker, ItemId::new(), "Swarm seat 1. A goal set before the invitation", Who::Agent(root))?;
        w.put_thing(make(regular))?;
        rooms::placed(w, regular, Some(space))?;
        let direct =
            |see| DoRoom::Invite { thing: worker, workspace: false, guest: PersonId::new(), may: May::Read, see };
        assert!(rooms::perform(w, &direct(See::FromNow), nova).is_err());
        rooms::perform(w, &direct(See::All), nova)?;
        for guest in [during, invite(w)?] {
            let grant = rooms::grant(w, guest)?.unwrap();
            assert_eq!(grant.cutoff(regular), Some(0));
            assert_eq!(grant.cutoff(worker), None);
        }
        Ok(())
    })?;
    Ok(())
}

#[test]
fn swarm_board_a_neighbour_can_read_both_findings_after_a_restart() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("nova.db");
    let mut store = Store::open(&path)?;
    let ((root, who), _) = store.write(Keep::Disk, |w| {
        let (root, who) = checking(w)?;
        complete(w, root, Ok(("tree".into(), 25.)))?;
        let other = ThingId::new();
        let mut it =
            Thing::new(other, w.thing(root)?.unwrap().workspace, Kind::Thread { pick: None }, "Worker".into(), w.now);
        it.from = Some(root);
        it.lane = Some(Box::default());
        w.put_thing(it)?;
        w.change_thing(root, |t| t.swarm.as_mut().unwrap().members.push(other))?;
        for text in ["Cold 42", "Warm 17"] {
            post(w, root, other, ItemId::new(), Action::Finding { finding: text.into() })?;
        }
        Ok((root, who))
    })?;
    drop(store);
    let mut store = Store::open(&path)?;
    store.write(Keep::Soon, |w| {
        let (_, board) = owner(w, root)?;
        let read = view(w, root, &board, who, None)?;
        assert!(read.contains("Cold 42") && read.contains("Warm 17"), "{read}");
        assert_eq!(round(w, who)?.seen, 0, "a read does not consume another turn's update");
        assert!(action(json!({"after":0})).is_ok());
        assert!(action(json!({"after":-1})).is_err());
        assert!(w.oldest_after(root, u64::MAX, 1)?.is_empty());
        let after = round(w, board.members[1])?.found - 1;
        let read = view(w, root, &board, who, Some(after))?;
        assert!(read.contains("Warm 17") && !read.contains("Cold 42"));
        assert!(action(json!({"after":1,"attempt":true})).is_err());
        Ok(())
    })?;
    Ok(())
}

#[test]
fn swarm_board_updates_page_through_every_neighbours_findings_without_repeating_them() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut store = Store::open(&temp.path().join("nova.db"))?;
    store.write(Keep::Disk, |w| {
        let (root, who) = checking(w)?;
        complete(w, root, Ok(("tree".into(), 25.)))?;
        let (_, mut board) = owner(w, root)?;
        let space = w.thing(root)?.unwrap().workspace;
        for seat in 1..=4 {
            let id = ThingId::new();
            let mut it = Thing::new(id, space, Kind::Thread { pick: None }, format!("Seat {seat}"), w.now);
            it.from = Some(root);
            it.lane = Some(Box::default());
            w.put_thing(it)?;
            board.members.push(id);
        }
        let mut expected = vec![];
        for n in 0..34 {
            let seat = n % 4 + 1;
            let text = format!("Step {n}");
            post(w, root, board.members[seat], ItemId::new(), Action::Finding { finding: text.clone() })?;
            if seat < 4 {
                expected.push((format!("Seat {seat}"), text));
            }
            if n == 14 {
                for _ in 0..140 {
                    w.add(root, ItemId::new(), None, Body::Note("Other work".into()))?;
                }
            }
        }
        let mut seen = vec![];
        let mut state = round(w, who)?;
        for _ in 0..12 {
            let read = view(w, root, &board, who, Some(state.seen))?;
            let page: Value = serde_json::from_str(read.lines().nth(1).unwrap()).unwrap();
            let findings: Vec<(String, String)> = serde_json::from_value(page["findings"].clone()).unwrap();
            assert!(findings.len() <= 12);
            seen.extend(findings);
            let Some(next) = page["next"].as_u64() else { break };
            assert!(next > state.seen && next <= w.last(root)?);
            state.seen = next;
            w.keep(ROUND, who.0, Some(&state))?;
        }
        assert_eq!(seen, expected);
        Ok(())
    })?;
    Ok(())
}
