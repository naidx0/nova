#![allow(clippy::unwrap_used)]
use super::*;
use nova_store::Store;

#[test]
fn swarm_board_three_neighbours_and_one_winner_at_thirty() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut store = Store::open(&temp.path().join("nova.db"))?;
    for count in [1, 2, 4, 5, 30] {
        let mut swarm = Swarm {
            members: (0..count).map(|_| ThingId::new()).collect(),
            attempts: 10,
            tried: 1,
            share: 10,
            lower: true,
            until: 100,
            best: None,
            pending: None,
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
            let read = view(w, &swarm, swarm.members[0])?;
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
