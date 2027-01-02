//! What one agent may do, where it differs from the others: behind the three dots of its row.

use nova_desk::settings::may;
use nova_desk::{Desk, words};
use nova_model::{AgentInfo, Rights};

use super::row::{Way, way};
use crate::float::Under;
use crate::nova::Nova;
use crate::press::choice;
use crate::start::Icon;

pub const AS_OTHERS: &str = "Default";

/// One press, for this agent on all computers of the person, and one that takes it back.
fn lets(nova: &mut Nova, agent: &str, label: &str, rights: Option<Rights>) {
    if nova.desk.agent_choice(agent) == rights {
        return;
    }
    let (agent, mut was) = (agent.to_owned(), vec![]);
    nova.act(|d| was = d.let_agent(&agent, rights));
    let now = rights.map_or(AS_OTHERS, |it| may(it).name);
    nova.tell_with(format!("{label}: {now}"), words::UNDO, move |n| {
        n.act(|d| was.iter().for_each(|(id, was)| d.let_agent_at(*id, &agent, *was)));
    });
}

/// What stands behind the three dots of an agent, and what a press on it opens there.
pub fn one(d: &Desk, at: usize, it: &AgentInfo, under: String) -> Option<(Icon, Way)> {
    let ways = d.agent_ways(at, &it.name);
    let (true, Some(everywhere)) = (ways.len() > 1, d.rights_at(at)) else { return None };
    let now = d.agent_choice(&it.name);
    let words = now.map_or("Permissions: default".into(), |now| format!("Permissions: {}", may(now).name));
    let (agent, label) = (it.name.clone(), it.label.clone());
    let gets = if everywhere == Rights::Auto && !it.can.holds_auto {
        words::asks_instead(vec![label.clone()])
    } else {
        may(everywhere).name.into()
    };
    let does = move |n: &mut Nova| {
        let line = |rights: Option<Rights>, name: &str, about: &str| {
            let (agent, label) = (agent.clone(), label.clone());
            choice(name, now == rights, move |n| lets(n, &agent, &label, rights)).detail(about)
        };
        let mut all = vec![line(None, AS_OTHERS, &gets)];
        all.extend(ways.iter().map(|it| line(Some(*it), may(*it).name, may(*it).about)));
        n.menu(Under::Node(under.clone()), "Permissions", all);
    };
    Some((icon(now.unwrap_or(everywhere)), way("may", &words, does)))
}

/// At the end of its row, where it differs.
pub fn differs(d: &Desk, at: usize, agent: &str) -> &'static str {
    d.agent_choice(agent).filter(|it| d.rights_at(at).is_some_and(|all| all != *it)).map_or("", |it| may(it).name)
}

/// Each that may do something else than all of them: "Codex: Bypass".
pub fn each(d: &Desk) -> String {
    let mut all: Vec<(&str, String)> = vec![];
    for (at, _) in d.own_computers() {
        for it in d.agents_at(at).unwrap_or_default().iter().filter(|it| it.version.is_some()) {
            let may = differs(d, at, &it.name);
            if !may.is_empty() && all.iter().all(|one| one.0 != it.name) {
                all.push((&it.name, format!("{}: {may}", it.label)));
            }
        }
    }
    all.into_iter().map(|it| it.1).collect::<Vec<_>>().join(", ")
}

pub fn icon(rights: Rights) -> Icon {
    match rights {
        Rights::All => Icon::MayAll,
        Rights::Auto => Icon::MayAuto,
        Rights::Asks => Icon::MayAsks,
        Rights::Reads => Icon::MayReads,
    }
}
