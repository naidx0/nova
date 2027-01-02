//! Which other programs may start sessions in Nova: the one place where the person opens that, says yes, sees what each did
//! last and takes it back. What there is to say is `nova_desk::door`.

use std::path::Path;

use nova_desk::door::{Doors, GETS_NONE, HERE_NOW, LET_IN, NOTHING_YET, OPEN, OPEN_ABOUT, PROGRAMS, TAKE_BACK, asks};
use nova_desk::settings::{may, ways};
use nova_desk::words;
use nova_model::door::{Asking, Program};
use nova_model::{CallerId, DoDoor, Rights};
use stencil_ui::{Document, NodeId, ui};

use super::row::switch_line;
use super::settings;
use crate::clock;
use crate::float::Under;
use crate::nova::Nova;
use crate::press::{choice, press};
use crate::start::Icon;

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let all = nova.desk.doors();
    ui!(retain doc, at =>
        <div class="programs">
            if !all.is_empty() { {|doc: &mut Document, at| settings::head(doc, at, PROGRAMS)} }
            for it in all.iter(), key = it.at {
                <div>{|doc: &mut Document, at| one_computer(doc, at, it, all.len() > 1, asks_with(&nova.data))}</div>
            }
        </div>
    )
}

fn one_computer(doc: &mut Document, at: NodeId, it: &Doors, several: bool, asks_with: String) -> NodeId {
    let (on, here, open) = (it.at, it.here, it.door.open);
    // One yes waits at a time to be read: what else asks comes after it, and never under a finger that was on its way.
    ui!(retain doc, at =>
        <div>
            if here {
                <div title={OPEN_ABOUT}>{|doc: &mut Document, at| switch_line(doc, at, "settings-line", (OPEN, None), ("programs-open", OPEN), open, move |n| {
                    n.act(|d| d.do_door(on, DoDoor::Open(!open)));
                })}</div>
            }
            if let Some(why) = &it.door.broken { <div class="settings-line"><span class="settings-is">{why}</span></div> }
            if here && open {
                <div class="settings-line"><span>"To connect an app, run"<span class="settings-about">{&asks_with}</span></span>
                    <button id="programs-how" class="act" on:click={press({ let asks_with = asks_with.clone(); move |n| { n.copy(asks_with.clone()); n.tell("Copied"); } })}>"Copy"</button></div>
                for one in it.door.asks.iter(), key = one.id.0 {
                    <div>{|doc: &mut Document, at| who_asks(doc, at, on, one)}</div>
                }
            }
            for one in it.door.programs.iter(), key = one.id.0 {
                <div>{|doc: &mut Document, at| program(doc, at, it, one, several)}</div>
            }
        </div>
    )
}

/// The words for a terminal or a script, with the program that is there after an update as well. Quotes only where they are
/// needed: PowerShell takes a line that begins with one for mere words.
fn asks_with(data: &Path) -> String {
    let quoted = |it: &Path| {
        let it = it.display().to_string();
        if it.contains(' ') { format!("\"{it}\"") } else { it }
    };
    let me = quoted(&crate::setup::command());
    let other = crate::start::folder(&[]).is_none_or(|usual| usual != data);
    let data = if other { format!(" --data {}", quoted(data)) } else { String::new() };
    format!("{me} ask \"My script\" --key nova.key{data}")
}

fn who_asks(doc: &mut Document, at: NodeId, on: usize, it: &Asking) -> NodeId {
    let id = it.id;
    ui!(retain doc, at =>
        <div class="settings-line program-asks"><span>{&it.name}<span class="settings-about">{asks(&it.code)}</span><span class="settings-about">{GETS_NONE}</span></span>
            <button class="act program-no" on:click={press(move |n| n.act(|d| d.do_door(on, DoDoor::No { id })))}>"Don't allow"</button>
            <button class="act program-yes" on:click={press(move |n| { n.act(|d| d.do_door(on, DoDoor::Let { id, may: Rights::Asks })); super::shows_more(n); })}>{LET_IN}</button>
        </div>
    )
}

fn program(doc: &mut Document, at: NodeId, of: &Doors, it: &Program, several: bool) -> NodeId {
    let (on, id, is) = (of.at, it.id, it.may);
    let name = if several && !of.here { format!("{}, on {}", it.name, of.on) } else { it.name.clone() };
    let (since, under) = (it.since, format!("program-may-{}", id.0));
    ui!(retain doc, at =>
        <div class="settings-line program-one"><span>{&name}
                <span class="settings-about">
                    if it.here { {HERE_NOW} } else { {|doc: &mut Document, at| clock::tells(doc, at, since, |ms| format!("Allowed {}", words::passed(ms)))} }
                </span>
                <span class="settings-about">
                    if let Some((then, what)) = &it.last {
                        {|doc: &mut Document, at| { let what = what.clone(); clock::tells(doc, at, *then, move |ms| format!("{what}, {}", words::passed(ms))) }}
                    } else { {NOTHING_YET} }
                </span>
            </span>
            if of.here {
                <button id={&under} class="act program-may" aria-haspopup="menu" aria-label={format!("Permissions of {}: {}", it.name, may(is).name)} on:click={press({ let under = under.clone(); move |n| chooses(n, on, id, is, &under) })}>{may(is).name}<i:{Icon::ChevronDown12} class="caret"/></button>
            } else { <span class="settings-is">{may(is).name}</span> }
            <button class="act program-end" on:click={press(move |n| n.act(|d| d.do_door(on, DoDoor::End { id })))}>{TAKE_BACK}</button>
        </div>
    )
}

fn chooses(nova: &mut Nova, on: usize, id: CallerId, is: Rights, under: &str) {
    let one = |it: &nova_desk::settings::May| {
        let rights = it.rights;
        choice(it.name, rights == is, move |n| n.act(|d| d.do_door(on, DoDoor::May { id, may: rights })))
            .detail(it.about)
    };
    let all = ways(Some(is)).map(one).collect();
    nova.menu(Under::Node(under.into()), "Permissions", all);
}
