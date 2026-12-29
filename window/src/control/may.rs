//! What agents may do: one choice for all of them, on all computers of the person. First in the settings.

use nova_desk::settings::{AGENTS_MAY, STILL, may, ways};
use nova_desk::{connected::here, words};
use nova_model::{Lasting, Rights, Tool};
use stencil_ui::{Document, NodeId, ui};

use crate::nova::Nova;
use crate::press::press;
use crate::rove::{several, stop};
use crate::start::Icon;

/// Its name for the code.
fn key(rights: Rights) -> &'static str {
    match rights {
        Rights::All => "bypass",
        Rights::Auto => "auto",
        Rights::Asks => "asks",
        Rights::Reads => "reads",
    }
}

/// The person wants another choice for each computer.
#[derive(Default)]
struct Each(bool);

/// One press, for all of them, and one that takes it back.
pub fn lets(nova: &mut Nova, rights: Rights) {
    let mut was = vec![];
    nova.act(|d| was = d.let_all(rights));
    if was.iter().all(|it| it.1 == rights) {
        return;
    }
    nova.tell_with(format!("{AGENTS_MAY}: {}", may(rights).name), words::UNDO, move |n| {
        n.act(|d| was.iter().for_each(|(at, was)| d.let_agents(*at, *was)));
    });
}

/// One quiet row under the box of the very first page. What holds without a press is on already, and one press changes it
/// for all agents. `STILL` and what each means come with the pointer.
pub fn once(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    const ALL: [Rights; 3] = [Rights::Auto, Rights::All, Rights::Asks];
    let id = |it| format!("may-once-{}", key(it));
    let d = &nova.desk;
    let now = d.rights_everywhere().unwrap_or(Rights::Auto);
    let all = ALL.map(|it| (id(it), may(it).name.to_owned(), it));
    let node = ui!(retain doc, at =>
        <div class="may-once"><span>"Agents may"</span>{|doc: &mut Document, at| several(doc, at, AGENTS_MAY, "several", all, now, lets)}</div>
    );
    for it in ALL {
        // Who has no check of its own is named there too.
        let tip = [vec![may(it).about.to_owned()], d.differs(here(d).unwrap_or_default(), it)].concat().join(". ");
        if let Some(one) = doc.get_element_by_id(&id(it)) {
            doc.set_attr(one, "title", tip);
        }
    }
    node
}

/// The three of them, large.
fn three(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let d = &nova.desk;
    let (now, home) = (d.rights_everywhere(), here(d).unwrap_or_default());
    ui!(retain doc, at =>
        <div class="may-three" role="radiogroup" aria-label={AGENTS_MAY}>
            for it in ways(now), key = key(it.rights) {
                <button id={format!("agents-may-{}", key(it.rights))} class="may-one" class:on={now == Some(it.rights)} role="radio" title={if it.rights == Rights::Asks { STILL } else { "" }}
                    aria-checked={(now == Some(it.rights)).to_string()} tabindex={stop(now.unwrap_or(Rights::Asks) == it.rights)}
                    on:click={press(move |n| lets(n, it.rights))}>
                    <span class="may-says"><b>{it.name}</b><span class="may-about">{it.about}</span>
                        for says in d.differs(home, it.rights), key = says.clone() { <span class="may-who">{says}</span> }
                    </span>
                    <span class="ticks">if now == Some(it.rights) { <i:check/> }</span>
                </button>
            }
        </div>
    )
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let d = &nova.desk;
    let all: Vec<_> =
        d.own_computers().into_iter().filter_map(|(at, it)| Some((at, it.name.to_owned(), d.rights_at(at)?))).collect();
    let each = all.len() > 1 && (nova.see::<Each>().0 || d.rights_everywhere().is_none());
    let lasting: Vec<_> = d.lasting().into_iter().map(|(at, it)| (at, it.clone())).collect();
    let late = d.as_begun();
    ui!(retain doc, at =>
        <div class="may-do">
            <h3 class="head centre-head">{AGENTS_MAY}</h3>
            {|doc: &mut Document, at| three(doc, at, nova)}
            if !late.is_empty() {
                <div class="settings-line may-late"><span>{words::as_begun(late.len())}</span>
                    <button id="may-stop" class="act" on:click={press(|n| n.act(|d| d.as_begun().into_iter().for_each(|it| d.stop(it))))}>{if late.len() == 1 { "Stop it" } else { "Stop them" }}</button></div>
            }
            if each {
                for (at, name, may) in all.iter(), key = *at {
                    <div class="settings-line"><span>{format!("On {name}")}</span>
                        {|doc: &mut Document, at_| {
                            let at = *at;
                            let one = ways(Some(*may)).map(|it| (format!("may-{at}-{}", key(it.rights)), it.name.to_owned(), it.rights));
                            several(doc, at_, name, "several", one, *may, move |n, it| n.act(|d| d.let_agents(at, it)))
                        }}
                    </div>
                }
            } else if all.len() > 1 {
                <button id="may-each" class="act bare" on:click={press(|n| { n.my::<Each>().0 = true; n.changed(nova_desk::Show::Control); })}>"Choose for each computer"</button>
            }
            if !lasting.is_empty() {
                <h4 class="head may-head">"Always allowed"</h4>
                for (n, (at, it)) in lasting.iter().enumerate(), key = format!("{at} {it:?}") {
                    <div class="settings-line"><span>{allowed(nova, *at, it, all.len() > 1)}</span>
                        <button id={format!("may-drop-{n}")} class="act" on:click={press({ let (at, it) = (*at, it.clone()); move |n| n.act(|d| d.drop_lasting(at, &it)) })}>"Ask again"</button></div>
                }
            }
        </div>
    )
}

/// "Claude Code uses Chrome", and on which computer when there are several.
fn allowed(nova: &Nova, at: usize, it: &Lasting, several: bool) -> String {
    let d = &nova.desk;
    let agent = d.agents_at(at).and_then(|all| all.iter().find(|one| one.name == it.agent));
    let agent = agent.map_or(&*it.agent, |it| &*it.label);
    let what = if let Tool::Other(name) = &it.tool { &**name } else { "something" };
    let on = if several { format!(", on {}", d.nick(at)) } else { String::new() };
    format!("{agent} uses {what}{on}")
}
