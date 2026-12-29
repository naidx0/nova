//! What the agent of this session may do: a small sign at the box that says what holds now. It opens the choices for this
//! session alone.

use nova_desk::settings::{May, may, ways};
use nova_model::{Rights, ThingId};
use stencil_ui::{Document, NodeId, ui};

use crate::float::Under;
use crate::nova::Nova;
use crate::press::{choice, press};
use crate::start::Icon;

fn id(thing: ThingId) -> String {
    format!("may-here-{thing}")
}

pub fn sign(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let now = nova.desk.holds_here(thing);
    let own = nova.desk.own_rights(thing).is_some();
    // What holds for this agent everywhere is known. The word is there for what holds only here, also when it can do no other.
    let differs = nova.desk.usual_rights(thing) != now;
    ui!(retain doc, at =>
        <div class="may-place">
            if let Some(now) = now {
                <button id={id(thing)} class="act bare may-here" aria-haspopup="menu"
                    title={if own { "What agents may do, just in this session" } else { "What agents may do" }}
                    aria-label={format!("What agents may do: {}{}", may(now).name, if own { ", just in this session" } else { "" })}
                    on:click={press(move |n| opens(n, thing))}>
                    <i:{match now { Rights::All => Icon::MayAll, Rights::Auto => Icon::MayAuto, Rights::Asks => Icon::MayAsks, Rights::Reads => Icon::MayReads }}/>
                    if differs { <span class="fades">{may(now).word}</span> }
                </button>
            }
        </div>
    )
}

fn opens(nova: &mut Nova, thing: ThingId) {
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
    let all = ways(Some(now)).filter(|it| it.rights >= least).map(one).collect();
    nova.menu(Under::Node(id(thing)), "What agents may do in this session", all);
}
