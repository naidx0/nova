//! What goes along with a yes, each thing with a tick that one can take away. In groups, so that hundreds are one line, and
//! what matters most is seen first.

use stencil_ui::{Document, NodeId, ui};

use super::yes::Asked;
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;
use crate::unroll::rolls;

#[derive(Clone, Default)]
pub struct Picks(pub Vec<Group>);

#[derive(Clone)]
pub struct Group {
    pub name: &'static str,
    /// One sees what is in it.
    pub open: bool,
    pub all: Vec<Pick>,
}

#[derive(Clone)]
pub struct Pick {
    pub name: String,
    pub under: String,
    pub on: bool,
}

impl Group {
    fn many(&self) -> usize {
        self.all.iter().filter(|it| it.on).count()
    }
}

impl Picks {
    /// Those with a tick, counted through all groups.
    pub fn on(&self) -> Vec<usize> {
        let all = self.0.iter().flat_map(|it| &it.all).enumerate();
        all.filter(|(_, it)| it.on).map(|(n, _)| n).collect()
    }
}

fn changes(nova: &mut Nova, group: usize, does: impl FnOnce(&mut Group)) {
    if let Some(it) = nova.my::<Asked>().picks().and_then(|it| it.0.get_mut(group)) {
        does(it);
    }
}

fn tick(doc: &mut Document, at: NodeId, on: bool) -> NodeId {
    ui!(retain doc, at => <i class="yes-box">if on { <i:check/> }</i>)
}

/// `still`: the yes is said, so nothing of it changes any more.
pub(super) fn draw(doc: &mut Document, at: NodeId, picks: &Picks, still: bool) -> NodeId {
    ui!(retain doc, at =>
        <div id="yes-picks" class="yes-picks scrolls" role="group" aria-label="What goes">
            for (g, group) in picks.0.iter().enumerate(), key = g {
                <div class="yes-group">
                    <div class="yes-group-top">
                        <button id={format!("yes-group-{g}")} class="yes-along" role="checkbox" disabled={still}
                            aria-checked={if group.many() == 0 { "false" } else if group.many() == group.all.len() { "true" } else { "mixed" }}
                            on:click={press(move |n| changes(n, g, |it| {
                                let on = it.many() == 0;
                                it.all.iter_mut().for_each(|it| it.on = on);
                            }))}>
                            {|doc: &mut Document, at| tick(doc, at, group.many() > 0)}
                            <span class="yes-pick-name">{group.name}</span>
                            <span class="yes-many digits">{if group.many() == group.all.len() { group.all.len().to_string() } else { format!("{} of {}", group.many(), group.all.len()) }}</span>
                        </button>
                        <button id={format!("yes-show-{g}")} class="act bare" aria-expanded={group.open.to_string()} on:click={press(move |n| changes(n, g, |it| it.open = !it.open))}>
                            {if group.open { "Hide" } else { "Show" }}</button>
                    </div>
                    {|doc: &mut Document, at| rolls(doc, at, group.open, |doc, at| within(doc, at, g, group, still))}
                </div>
            }
        </div>
    )
}

fn within(doc: &mut Document, at: NodeId, g: usize, group: &Group, still: bool) -> NodeId {
    ui!(retain doc, at =>
        <div class="yes-group-in">
            for (n, pick) in group.all.iter().enumerate(), key = n {
                <button id={format!("yes-pick-{g}-{n}")} class="yes-along" role="checkbox" disabled={still} aria-checked={pick.on.to_string()}
                    on:click={press(move |nova| changes(nova, g, |it| if let Some(it) = it.all.get_mut(n) { it.on = !it.on }))}>
                    {|doc: &mut Document, at| tick(doc, at, pick.on)}
                    <span class="yes-pick-name fades">{&pick.name}</span>
                    <span class="yes-pick-under fades">{&pick.under}</span>
                </button>
            }
        </div>
    )
}
