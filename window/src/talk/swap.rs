//! Another model is chosen while one works: in the box who is at it, an arrow and who comes next. In the talk one quiet
//! line where it changed.

use nova_desk::{Run, words};
use nova_model::{ItemId, Pick, ThingId};
use stencil_ui::{Document, NodeId, ui};

use crate::marks;
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;

fn sign(doc: &mut Document, at: NodeId, agent: &str) -> NodeId {
    let is = marks::agent(agent);
    ui!(retain doc, at => <span class="swap-sign" aria-hidden="true"><i:{is}/></span>)
}

/// Before the word that opens the models. A press on the one at work and it stays.
pub fn before(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let it = nova.desk.swap(thing);
    ui!(retain doc, at =>
        <div class="swap" class:swapping={it.is_some()}>
            if let Some(it) = it {
                if let Some((from, to)) = &it.accounts {
                    <button class="act bare swap-now" title={format!("Keep {from}")} aria-label={format!("{from} is working. Keep it")}
                        on:click={press(move |n| { n.act(|d| d.stay(thing)); n.focus_box(); })}><span class="swap-account">{from}</span></button>
                    <span class="swap-to" aria-hidden="true"><i:arrow-right class="small"/></span>
                    <span class="swap-account">{to}</span>
                } else {
                <button class="act bare swap-now" title={format!("Keep {}", it.now.whole())} aria-label={format!("{} is working. Keep it", it.now.whole())}
                    on:click={press(move |n| { n.act(|d| d.stay(thing)); n.focus_box(); })}>
                    if it.same {
                        <span>{it.now.effort}</span>
                    } else {
                        {|doc: &mut Document, at| sign(doc, at, &it.now.agent)}
                        <span class="swap-name">{it.now.name}</span>
                    }
                </button>
                <span class="swap-to" aria-hidden="true"><i:arrow-right class="small"/></span>
                if !it.same { {|doc: &mut Document, at| sign(doc, at, &it.next.agent)} }
                }
            }
        </div>
    )
}

/// Behind it: the press that does not wait for the end of the turn, and then only for the tool that runs.
pub fn now(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let it = nova.desk.swap(thing);
    let (can, waits) = it.map_or((false, false), |it| (!it.goes, it.waits));
    ui!(retain doc, at =>
        <div class="swap">
            if can {
                <button id={format!("switch-{thing}")} class="act switch-now" on:click={press(move |n| { n.act(|d| d.switch_now(thing)); n.focus_box(); })}>{words::SWITCH_NOW}</button>
            } else if waits {
                <span class="switch-waits" role="status">{words::AFTER_STEP}</span>
            }
        </div>
    )
}

/// In the talk of a helper it says where as well, and under the pointer all of it.
pub fn line(doc: &mut Document, node: NodeId, nova: &Nova, (thing, id): (ThingId, ItemId), who: &Pick) -> NodeId {
    let it = nova.desk.speaker(thing, who);
    let (says, whole) = match nova.desk.run_from(thing, id, who) {
        Some(run) => (run.brief.clone(), Some(all_of(&run))),
        None => (it.name, None),
    };
    ui!(retain doc, node => <p class="speaks" title={whole}>{|doc: &mut Document, at| sign(doc, at, &it.agent)}<span class="fades">{says}</span></p>)
}

/// All of it, for the pointer.
fn all_of(run: &Run) -> String {
    format!("{}\n{}", run.says.join(", "), run.folder).trim_end().to_owned()
}

/// The same line over the first that a helper said or did in a run. Most rows have none, and no place for one.
pub fn begins(doc: &mut Document, node: NodeId, all: &[Run]) {
    let had = doc.children(node).iter().any(|it| doc.has_class(*it, "begins-here"));
    if all.is_empty() && !had {
        return;
    }
    let at = ui!(retain doc, node =>
        <div class="begins-here">
            for (n, it) in all.iter().enumerate(), key = n { <p class="speaks" title={all_of(it)}>{|doc: &mut Document, at| sign(doc, at, &it.agent)}<span class="fades">{&it.brief}</span></p> }
        </div>
    );
    if let Some(first) = doc.children(node).first().copied().filter(|it| *it != at) {
        doc.insert_before(node, at, Some(first));
    }
}
