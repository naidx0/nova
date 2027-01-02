//! What goes along with a yes, each thing with a tick that one can take away. In groups, so that hundreds are one line, and
//! what matters most is seen first.

use stencil_ui::{Document, NodeId, ui};

use super::yes::Asked;
use crate::control::differs::{self, Sides};
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;
use crate::unroll::rolls;

#[derive(Clone, Default)]
pub struct Picks(pub Vec<Group>);

/// What of a group one can take away or add.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Ticks {
    /// Each of them, and all at once.
    #[default]
    All,
    /// Each by itself: nobody adds these by a press for many.
    Each,
    /// None. They cannot go, and each says why.
    No,
}

#[derive(Clone)]
pub struct Group {
    pub name: &'static str,
    pub ticks: Ticks,
    /// One sees what is in it.
    pub open: bool,
    pub all: Vec<Pick>,
}

#[derive(Clone, Default)]
pub struct Pick {
    pub name: String,
    pub under: String,
    /// What one should know of it before the yes. It stands there whole, in a line of its own.
    pub does: String,
    pub on: bool,
    /// Two computers have it and not the same. Then it is no row with a tick.
    pub sides: Option<Sides>,
}

impl Group {
    fn many(&self) -> usize {
        self.all.iter().filter(|it| it.on).count()
    }

    fn two_sided(&self) -> bool {
        self.all.iter().any(|it| it.sides.is_some())
    }

    fn says(&self) -> String {
        let (on, all) = (self.many(), self.all.len());
        if on == all || self.ticks == Ticks::No { all.to_string() } else { format!("{on} of {all}") }
    }
}

impl Picks {
    /// Those with a tick, counted through all groups.
    pub fn on(&self) -> Vec<usize> {
        let all = self.0.iter().flat_map(|it| &it.all).enumerate();
        all.filter(|(_, it)| it.on).map(|(n, _)| n).collect()
    }

    /// So many of those change something. What stays as it is at both is only kept in mind.
    pub(super) fn change(&self) -> usize {
        let all = self.0.iter().flat_map(|it| &it.all);
        all.filter(|it| it.on && it.sides.as_ref().is_none_or(Sides::change)).count()
    }
}

fn changes(nova: &mut Nova, group: usize, does: impl FnOnce(&mut Group)) {
    if let Some(it) = nova.my::<Asked>().picks().and_then(|it| it.0.get_mut(group)) {
        does(it);
    }
}

/// One of them is another one now.
pub fn alters(nova: &mut Nova, group: usize, n: usize, does: impl FnOnce(&mut Pick)) {
    changes(nova, group, |it| {
        if let Some(it) = it.all.get_mut(n) {
            does(it);
        }
    });
}

/// All with two sides in the question that stands there.
pub fn sides(nova: &mut Nova) -> impl Iterator<Item = &mut Sides> {
    let all = nova.my::<Asked>().picks().into_iter().flat_map(|it| &mut it.0);
    all.flat_map(|it| &mut it.all).filter_map(|it| it.sides.as_mut())
}

fn tick(doc: &mut Document, at: NodeId, on: bool) -> NodeId {
    ui!(retain doc, at => <i class="yes-box">if on { <i:check/> }</i>)
}

/// `still`: the yes is said, so nothing of it changes any more.
pub(super) fn draw(doc: &mut Document, at: NodeId, picks: &Picks, still: bool) -> NodeId {
    ui!(retain doc, at =>
        <div id="yes-picks" class="yes-picks scrolls soft-end" role="group" aria-label="What is included">
            for (g, group) in picks.0.iter().enumerate(), key = g {
                <div class="yes-group" class:two-sided={group.two_sided()}>
                    <div class="yes-group-top">
                        if group.ticks == Ticks::All { <button id={format!("yes-group-{g}")} class="yes-along" role="checkbox" disabled={still}
                            aria-checked={if group.many() == 0 { "false" } else if group.many() == group.all.len() { "true" } else { "mixed" }}
                            on:click={press(move |n| changes(n, g, |it| {
                                let on = it.many() == 0;
                                it.all.iter_mut().for_each(|it| it.on = on);
                            }))}>
                            {|doc: &mut Document, at| tick(doc, at, group.many() > 0)}
                            <span class="yes-pick-name">{group.name}</span>
                            <span class="yes-many digits">{group.says()}</span>
                        </button> } else { <p class="yes-along yes-still">
                            <span class="yes-pick-name">{group.name}</span>
                            <span class="yes-many digits">{group.says()}</span>
                        </p> }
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
    if group.two_sided() {
        return differs::draws(doc, at, g, &group.all);
    }
    ui!(retain doc, at =>
        <div class="yes-group-in">
            if group.ticks == Ticks::No { for (n, pick) in group.all.iter().enumerate(), key = n {
                <p class="yes-along yes-still">
                    <span class="yes-pick-name fades">{&pick.name}</span>
                    <span class="yes-pick-under fades">{&pick.under}</span>
                </p>
            } } else { for (n, pick) in group.all.iter().enumerate(), key = n {
                <button id={format!("yes-pick-{g}-{n}")} class="yes-along" class:tall={!pick.does.is_empty()} role="checkbox" disabled={still} aria-checked={pick.on.to_string()}
                    on:click={press(move |nova| changes(nova, g, |it| if let Some(it) = it.all.get_mut(n) { it.on = !it.on }))}>
                    {|doc: &mut Document, at| tick(doc, at, pick.on)}
                    <span class="yes-pick-name fades">{&pick.name}</span>
                    <span class="yes-pick-under fades">{&pick.under}</span>
                    if !pick.does.is_empty() { <span class="yes-pick-does">{&pick.does}</span> }
                </button>
            } }
        </div>
    )
}
