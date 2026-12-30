//! Commands whose completion belongs to a session.

use crate::{terminal, turn::Order};
use nova_model::{RunId, ThingId};
use nova_store::{Result, Write};
use uuid::Uuid;

pub fn begin(w: &mut Write, owner: ThingId, id: Uuid, _run: Option<RunId>, _explicit: bool) -> Result<()> {
    w.keep(terminal::WAKE, id, Some(&owner))
}

pub fn restart(w: &mut Write, orders: &mut Vec<(ThingId, Order)>) -> Result<()> {
    for (id, _) in w.all_kept::<ThingId>(terminal::WAKE)? {
        orders.extend(terminal::report(w, ThingId(id), Some("was interrupted before its exit code arrived"))?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{acts, terminal};
    use nova_model::*;
    use nova_store::{Keep, Store, Turn};

    #[test]
    fn command_storm() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("nova.db");
        let mut store = Store::open(&path)?;
        let mut seed = 73u32;
        for round in 0..128 {
            let (owner, term, space, run) = (ThingId::new(), ThingId::new(), WorkspaceId::new(), RunId::new());
            let mut order = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];
            for at in 1..order.len() {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                order.swap(at, seed as usize % (at + 1));
            }
            let pick = |agent: &str| Pick { agent: agent.into(), model: None, effort: None };
            store.write(Keep::Disk, |w| {
                w.put_workspace(Workspace::new(space, "Work".into(), None, w.now))?;
                w.put_thing(Thing::new(owner, space, Kind::Thread { pick: Some(pick("a")) }, "Work".into(), w.now))?;
                Ok(())
            })?;
            let (mut pending, mut told, mut began) = (false, false, false);
            for action in order {
                if action == 7 {
                    drop(store);
                    store = Store::open(&path)?;
                }
                store.write(Keep::Disk, |w| {
                    let act =
                        |w: &mut Write, a| acts::perform(w, &a, Who::Me, ThingId::new(), true, |_| true).map(drop);
                    match action {
                        0 => {
                            let mut it = Thing::new(
                                term,
                                space,
                                Kind::Terminal { shell: Some("check".into()) },
                                "check".into(),
                                w.now,
                            );
                            it.from = Some(owner);
                            w.put_thing(it)?;
                            w.set_turn(owner, Some(&Turn { run, agent: "a".into(), at: w.now }))?;
                            begin(w, owner, term.0, Some(run), true)?;
                            pending = true;
                            began = true;
                        }
                        1 | 2 if began => {
                            terminal::report(w, term, Some("ended with exit code 3"))?;
                            told |= pending;
                            pending = false;
                        }
                        3 if began => {
                            crate::turn::stops(w, owner)?;
                            pending = false;
                        }
                        4 if began => {
                            terminal::report(w, term, None)?;
                            pending = false;
                        }
                        5 if began && w.thing(term)?.is_some() => {
                            act(w, Act::Settle { id: term, settled: true })?;
                            pending = false;
                        }
                        6 if began && w.thing(term)?.is_some() => {
                            act(w, Act::Delete { id: term })?;
                            pending = false;
                        }
                        7 => {
                            let mut orders = vec![];
                            restart(w, &mut orders)?;
                            assert!(orders.is_empty(), "restart began work: {order:?}");
                            pending = false;
                        }
                        8 => w.change_thing(owner, |it| it.kind = Kind::Thread { pick: Some(pick("b")) })?,
                        9 => {
                            acts::next(w, owner, ItemId::new(), "continue", Who::Me)?;
                        }
                        _ => {}
                    }
                    let reports = w
                        .newest(owner, 0, 20)?
                        .into_iter()
                        .filter(|i| matches!(&i.body, Body::Said(s) if s.text.contains("exit code 3")))
                        .count();
                    assert_eq!(reports, usize::from(told), "round {round}, {order:?}, at {action}");
                    Ok(())
                })?;
            }
        }
        Ok(())
    }
}
