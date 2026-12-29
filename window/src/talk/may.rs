//! What the agent may do in this session alone: a line behind its three dots. The box says nothing of it.

use nova_desk::settings::{May, may, ways};
use nova_model::{Kind, Rights, ThingId, of_account};
use stencil_kit::MenuItem;

use crate::control::may_one::icon;
use crate::float::Under;
use crate::left::change::guest;
use crate::nova::Nova;
use crate::press::{choice, item};
use crate::rooms;

/// `under`: the three dots, where the choices open. Nova's own talk, a room and a helper inside of a program have no choice of
/// their own.
pub fn line(nova: &Nova, thing: ThingId, under: String) -> Option<MenuItem> {
    let d = &nova.desk;
    let it = d.thing(thing)?;
    let own = matches!(it.kind, Kind::Thread { .. }) && !it.inside && d.nova() != Some(thing);
    let now = d.rights_of(thing).filter(|_| own && !guest(nova, thing) && rooms::of(nova, thing).is_none())?;
    let words = d.own_rights(thing).map_or("May: as in the settings".into(), |now| format!("May: {}", may(now).name));
    Some(item(icon(now), words, move |n| opens(n, thing, under.clone())))
}

fn opens(nova: &mut Nova, thing: ThingId, under: String) {
    let d = &nova.desk;
    let (Some(now), least) = (d.rights_of(thing), d.least_here(thing)) else { return };
    let (everywhere, asks) = (d.usual_rights(thing), d.asks_instead(thing));
    let one = |it: &'static May| {
        let about = match &asks {
            Some(asks) if it.rights == Rights::Auto => asks.clone(),
            _ if everywhere == Some(it.rights) => "As in the settings".into(),
            _ => String::new(),
        };
        let does = choice(it.name, now == it.rights, move |n| n.act_then_type(|d| d.let_here(thing, it.rights)));
        if about.is_empty() { does } else { does.detail(about) }
    };
    // Only what its program can be told, and what holds already.
    let can = d.pick_of(thing).map_or(vec![], |it| d.agent_ways(d.host_for(thing), of_account(&it.agent).0));
    let there = |it: Rights| can.contains(&it) || it == now || everywhere == Some(it);
    let all = ways(Some(now)).filter(|it| it.rights >= least && there(it.rights)).map(one).collect();
    nova.menu(Under::Node(under), "What agents may do in this session", all);
}
