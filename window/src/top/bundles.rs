//! The head of a group of tabs in the row: its name in its colour. A press folds the group to it, the right button has what can
//! be done with it, and who takes hold of it carries the whole group.

use std::collections::HashMap;

use nova_desk::{Bundle, COLOURS, Hold, Open, Strip, TabId, words};
use nova_model::ThingId;
use stencil_kit::MenuItem;
use stencil_kit::components::MenuChild;
use stencil_ui::{Document, Event, Key, NodeId, PointerButton, ui};

use super::{FRONT, GAP, LINE, MORE};
use crate::float::{self, Under};
use crate::left::change::{self, Named};
use crate::moving;
use crate::nova::Nova;
use crate::press::{choice, hand, item, press};
use crate::start::Icon;

#[cfg(test)]
mod tests;

/// The air around its name, the most of a name that shows, and what the number of a folded one takes.
const AIR: f32 = 24.0;
const LONG: f32 = 128.0;
const NUMBER: f32 = 20.0;
/// Where they would leave the tab in front too little for its name, each shows the first letter of its own.
const LETTER: f32 = 30.0;
/// As wide as the field in which it gets its name.
const NAMING: f32 = 140.0;
const COLOUR: [&str; COLOURS as usize] = ["Sand", "Coral", "Rose", "Violet", "Blue", "Teal", "Moss", "Stone"];

pub struct Head {
    pub it: Bundle,
    /// The first tab of it, whether or not that shows.
    pub first: TabId,
    count: usize,
    folded: bool,
    calls: bool,
    small: bool,
    pub wide: f32,
}

/// All groups that stand in the row. `names`: how long each name is, `room`: what the row has for them and the tabs.
pub fn heads(nova: &Nova, tabs: &[Open], names: &HashMap<String, f32>, room_for: f32) -> Vec<Head> {
    let one = |it: Bundle| {
        let ids = nova.desk.bundled(&it);
        let folded = nova.desk.is_folded(&it);
        let number = if folded { NUMBER } else { 0.0 };
        let name = names.get(&it.name).copied().unwrap_or(LONG).min(LONG).ceil();
        let wide = if change::is_naming(nova, &it) { NAMING } else { AIR + name + number };
        let calls =
            tabs.iter().any(|tab| ids.contains(&tab.id) && super::calls(nova, tab) && nova.desk.is_away(tab.id));
        Some(Head { first: *ids.first()?, count: ids.len(), folded, calls, small: false, wide, it })
    };
    let mut all: Vec<_> = nova.desk.bundles().into_iter().filter_map(one).collect();
    if room(&all) + FRONT + GAP + MORE + LINE > room_for {
        for head in all.iter_mut().filter(|head| !change::is_naming(nova, &head.it)) {
            (head.small, head.wide) = (true, LETTER);
        }
    }
    all
}

/// What they take of the row.
pub fn room(heads: &[Head]) -> f32 {
    heads.iter().map(|it| it.wide + GAP).sum()
}

pub fn hue(it: &Bundle) -> String {
    format!("var(--bundle-{})", it.colour)
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, head: &Head) -> NodeId {
    let (it, id) = (&head.it, head.first);
    let naming = change::is_naming(nova, it);
    let (tabs, does) = (super::many(head.count, "tab"), if head.folded { "Open the group" } else { "Fold the group" });
    let (folds, asks, enters, held) = (it.clone(), it.clone(), it.clone(), it.name.clone());
    ui!(retain doc, at =>
        <div id={format!("bundle-{id}")} class="bundle" class:folded={head.folded} class:small={head.small} role="button" tabindex="-1" aria-expanded={(!head.folded).to_string()}
            title={format!("{}, {tabs}\n{does}", it.name)} aria-label={format!("Group {}, {tabs}", it.name)}
            on:pointerdown={move |doc: &mut Document, ev: &mut Event| match ev.button {
                PointerButton::Primary => moving::grip(doc, ev, Hold::Bundle(id), &held),
                _ => {
                    let it = asks.clone();
                    float::asks(doc, ev, move |n, at| menu(n, &it, at));
                }
            }}
            on:click={press(move |n| n.act(|d| d.fold_bundle(&folds)))}
            on:keydown={move |doc: &mut Document, ev: &mut Event| {
                if ev.target == ev.current && matches!(ev.key, Some(Key::Enter | Key::Space)) {
                    ev.prevent();
                    let it = enters.clone();
                    hand(doc, move |n| n.act(|d| d.fold_bundle(&it)));
                }
            }}>
            if naming { {|doc: &mut Document, at| change::field(doc, at, Named::Bundle(it.clone()), &it.name)} }
            else if head.small { <span>{it.name.chars().take(1).collect::<String>()}</span> }
            else { <span class="grows fades">{&it.name}</span> }
            if head.folded && !head.small { <span class="bundle-many digits">{|doc: &mut Document, at| crate::count::bare(doc, at, &head.count.to_string())}</span> }
            if head.calls { <i class="needs calls"><i:asks/></i> }
        </div>
    )
}

/// Its colour, before a line of a menu.
fn dot(it: &Bundle, is: bool) -> MenuChild {
    let hue = hue(it);
    MenuChild::new(move |doc, at| {
        ui!(retain doc, at => <i class="bundle-dot" class:is={is} style:--hue={&*hue}></i>);
    })
}

fn menu(nova: &mut Nova, it: &Bundle, at: Under) {
    let with = |does: fn(&mut Nova, &Bundle)| {
        let it = it.clone();
        move |n: &mut Nova| does(n, &it)
    };
    let folded = nova.desk.is_folded(it);
    let (paints, under) = (it.clone(), at.clone());
    let does = press(move |n: &mut Nova| colours(n, &paints, under.clone()));
    let mut paint = MenuItem::new("Another colour").on_click(move |doc| does.now(doc));
    paint.lead = Some(dot(it, false));
    let all = vec![
        item(Icon::Pencil, "Rename", with(|n, it| change::name(n, Named::Bundle(it.clone())))),
        paint,
        item(
            if folded { Icon::ChevronRight12 } else { Icon::ChevronDown12 },
            if folded { "Open it" } else { "Fold it" },
            with(|n, it| n.act(|d| d.fold_bundle(it))),
        ),
        MenuItem::separator(),
        item(
            Icon::X,
            "Close its tabs, keep the group",
            with(|n, it| {
                n.act_then_type(|d| d.close_bundle(it));
                n.tell(format!("{} is kept under Saved groups", it.name));
            }),
        ),
        item(Icon::Undo, "Remove the group, keep its tabs", with(|n, it| n.act(|d| d.drop_bundle(it)))),
    ];
    nova.menu(at, "What to do with the group", all);
}

fn colours(nova: &mut Nova, it: &Bundle, at: Under) {
    let one = |(colour, name): (u8, &str)| {
        let (was, to) = (it.clone(), Bundle { colour, ..it.clone() });
        let lead = dot(&to, it.colour == colour);
        let mut line = choice(name, it.colour == colour, move |n| n.act(|d| d.rename_bundle(&was, to.clone())));
        line.lead = Some(lead);
        line
    };
    nova.menu(at, "The colour of the group", (0..COLOURS).zip(COLOUR).map(one).collect());
}

/// Into which group this page goes.
pub fn into(nova: &mut Nova, page: ThingId, at: Under) {
    let Some(tab) = tab_of(nova, page) else { return };
    let is = nova.desk.bundle_in(tab);
    let one = |it: Bundle| {
        let on = is.as_ref() == Some(&it);
        choice(it.name.clone(), on, move |n| n.act(|d| d.bundle(tab, Some(&it))))
    };
    let mut all: Vec<_> = nova.desk.bundles().into_iter().map(one).collect();
    all.push(item(Icon::Plus, "New group", move |n| {
        if let Some(new) = n.act(|d| d.new_bundle(tab)) {
            change::name(n, Named::Bundle(new));
        }
    }));
    if is.is_some() {
        all.push(item(Icon::X, "Out of its group", move |n| n.act(|d| d.bundle(tab, None))));
    }
    nova.menu(at, "Into which group", all);
}

/// The tab of the browser that this page is.
pub fn tab_of(nova: &Nova, page: ThingId) -> Option<TabId> {
    let is = |it: &Open| it.strip == Strip::Browser && it.main.thing() == Some(page);
    nova.desk.tabs().iter().find(|it| is(it)).map(|it| it.id)
}

/// Those that are closed, on a new tab. A press brings one back whole.
pub fn kept(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let all = nova.desk.kept_bundles();
    ui!(retain doc, at =>
        <div class="bundles-kept">
            if !all.is_empty() {
                <div class="lasts" role="group" aria-label="Saved groups">
                    <h3 class="head">"Saved groups"</h3>
                    for (it, pages) in all.iter(), key = format!("{} {}", it.colour, it.name) {
                        <div>{|doc: &mut Document, at| one(doc, at, it, &pages.iter().map(|page| &*page.name).collect::<Vec<_>>())}</div>
                    }
                </div>
            }
        </div>
    )
}

/// Its pages stay where they are, and for a moment it can come back as it was.
fn forgets(nova: &mut Nova, it: &Bundle) {
    let all = nova.desk.kept_bundles().into_iter().find(|(one, _)| one == it).map(|it| it.1);
    let pages: Vec<ThingId> = all.into_iter().flatten().map(|page| page.id).collect();
    let it = it.clone();
    nova.act(|d| d.drop_bundle(&it));
    nova.tell_with(format!("{} is forgotten", it.name), words::UNDO, move |n| n.act(|d| d.keep_bundle(&it, &pages)));
}

fn one(doc: &mut Document, at: NodeId, it: &Bundle, pages: &[&str]) -> NodeId {
    let (opens, gone) = (it.clone(), it.clone());
    let hue = hue(it);
    ui!(retain doc, at =>
        <div class="bundle-line">
            {|doc: &mut Document, at| crate::pages::leads(
                doc,
                at,
                false,
                |doc, at| ui!(retain doc, at => <span class="goes-picture"><i class="bundle-dot" style:--hue={&*hue}></i></span>),
                [&it.name, &pages.join(", ")],
                crate::pages::End::says(&pages.len().to_string()),
                press(move |n| n.act_then_type(|d| d.open_bundle(&opens))),
            )}
            <button class="icon small bundle-forget" title="Forget the group" aria-label={format!("Forget the group {}", it.name)} on:click={press(move |n| forgets(n, &gone))}><i:x/></button>
        </div>
    )
}
