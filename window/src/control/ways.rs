//! The ways at the left of the Inbox: what one sees of it, each place it comes from, and what Nova keeps. Up to the ninth
//! each has a key. What is over or still worked on stands among the filters.

use nova_model::brain::{Feed, Kind, Which};
use stencil_kit::MenuItem;
use stencil_ui::{Document, NodeId, ui};

use super::{Mine, Only, Page, came, change, itself, table};
use crate::count;
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;

/// So many places stand there by themselves.
const PLACES: usize = 6;

#[derive(Clone, PartialEq)]
enum To {
    Waits,
    Important,
    Everything,
    Sent,
    Later,
    From(String),
    Kept(Only),
}

struct Way {
    id: &'static str,
    to: To,
    name: &'static str,
    icon: Icon,
}

const FIRST: [Way; 5] = [
    Way { id: "way-needs-you", to: To::Waits, name: "Needs you", icon: Icon::Asks },
    Way { id: "came-inbox", to: To::Important, name: came::IMPORTANT, icon: Icon::Star },
    Way { id: "way-everything", to: To::Everything, name: came::EVERYTHING, icon: Icon::Inbox },
    Way { id: "way-sent", to: To::Sent, name: "Sent", icon: Icon::Sent },
    Way { id: "way-later", to: To::Later, name: "Later", icon: Icon::Clock },
];
const KEPT: [Way; 2] = [
    Way { id: "came-memory", to: To::Kept(Only::Memory), name: "Memory", icon: Icon::Memories },
    Way { id: "came-library", to: To::Kept(Only::Library), name: "Library", icon: Icon::Folder },
];

/// Which of them shows now. Nothing: a part that one comes to by the filters.
fn now(nova: &Nova, page: &Page) -> Option<To> {
    let look = &nova.desk.came().look;
    match page.only {
        Some(Only::Waits) => return Some(To::Waits),
        Some(Only::Sent) => return Some(To::Sent),
        Some(only @ (Only::Memory | Only::Library)) => return Some(To::Kept(only)),
        Some(Only::Works | Only::Done) => return None,
        None | Some(Only::All) => {}
    }
    match (&look.which, &look.feed) {
        (Which::Later, _) => Some(To::Later),
        (Which::Done, _) => None,
        (Which::Open, Some(key)) => Some(To::From(key.clone())),
        // What is looked for is looked for in everything.
        (Which::Open, None) if look.worth && look.words.trim().is_empty() => Some(To::Important),
        (Which::Open, None) => Some(To::Everything),
    }
}

/// Where it comes from. The agents are always there, so alone they are no choice, and they count from their first talk on.
/// One other alone is one: what agents may do with it is set where it shows.
pub fn sources(nova: &Nova) -> Vec<&Feed> {
    let shown = nova.desk.came().look.feed.as_ref();
    let is = |it: &&Feed| it.kind != Kind::Agent || it.open + it.later > 0 || shown == Some(&it.key);
    let feeds: Vec<_> = nova.desk.came().feeds().iter().filter(is).collect();
    if feeds.iter().any(|it| it.kind != Kind::Agent) { feeds } else { vec![] }
}

fn goes(nova: &mut Nova, to: To) {
    let on = now(nova, &nova.see::<Mine>().0.borrow()) == Some(to.clone());
    match to {
        // Pressed once more a source leads out again.
        To::From(_) if on => came::sees(nova, true),
        _ if on => {}
        To::Waits => came::part(nova, Only::Waits, Which::Open),
        To::Important => came::sees(nova, true),
        To::Everything => came::sees(nova, false),
        To::Sent => came::sent(nova),
        To::Later => came::part(nova, Only::All, Which::Later),
        To::From(key) => {
            // It alone, in place of several.
            nova.act(|d| d.make_table(|it| it.sift.feeds.clear()));
            came::looks(nova, |it| (it.feed, it.worth) = (Some(key), false));
        }
        To::Kept(only) => itself::inbox(nova, only),
    }
}

/// Its key.
pub fn nth(nova: &mut Nova, n: usize) {
    let from = sources(nova).into_iter().map(|it| To::From(it.key.clone()));
    if let Some(to) = FIRST.into_iter().map(|it| it.to).chain(from).nth(n) {
        goes(nova, to);
    }
}

fn one(doc: &mut Document, at: NodeId, it: Way, on: bool, many: u32, key: Option<usize>) -> NodeId {
    let Way { id, to, name, icon } = it;
    let heard = if many > 0 { format!("{name}, {many}") } else { name.into() };
    ui!(retain doc, at =>
        <button id={id} class="row rail-one" class:on={on} class:asks={to == To::Waits} aria-pressed={on.to_string()} aria-label={heard}
            title={key.map(|n| format!("{name}, {n}"))} on:click={press(move |n| goes(n, to.clone()))}>
            <i:{icon}/><span class="fades">{name}</span>if many > 0 { <span class="digits rail-many">{|doc: &mut Document, at| count::draw(doc, at, &many.to_string())}</span> }
        </button>
    )
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let (all, now) = (sources(nova), now(nova, page));
    let shown = |it: &&Feed| now == Some(To::From(it.key.clone()));
    let cut = if page.every_source || all.iter().skip(PLACES).any(shown) { all.len() } else { PLACES };
    let rest = all.len().saturating_sub(cut);
    let waits = nova.desk.needs_me() as u32;
    let first = FIRST.len();
    ui!(retain doc, at => <nav class="rail" aria-label="Inbox">
        <div class="rail-part" role="group" aria-label="Show only">
            for (n, it) in FIRST.into_iter().enumerate(), key = it.id {
                <div>{|doc: &mut Document, at| { let on = now.as_ref() == Some(&it.to); let many = if it.to == To::Waits { waits } else { 0 }; one(doc, at, it, on, many, Some(n + 1)) }}</div>
            }
        </div>
        <div class="rail-part" role="group" aria-label="Sources">
            for (n, it) in all.iter().take(cut).enumerate(), key = it.key.clone() {
                <button id={format!("from-{}", it.key)} class="row rail-one" class:on={shown(it)} class:wrong={!it.wrong.is_empty()} aria-pressed={shown(it).to_string()}
                    aria-label={if it.wrong.is_empty() { it.name.clone() } else { format!("{}, {}", it.name, it.wrong) }}
                    title={if !it.wrong.is_empty() { it.wrong.clone() } else if first + n < 9 { format!("{}, {}", it.name, first + n + 1) } else { it.name.clone() }}
                    on:click={{ let key = it.key.clone(); press(move |n| goes(n, To::From(key.clone()))) }}>
                    <span>{|doc: &mut Document, at| came::logo(doc, at, &it.key, it.kind, &it.name)}</span><span class="fades">{table::mailbox(nova, &it.name).0}</span>if !it.wrong.is_empty() { <i:{Icon::Wrong} class="rail-wrong"/> }
                </button>
            }
            if rest > 0 { <button id="more-sources" class="row rail-one" on:click={press(|n| change(n, |page, _| page.every_source = true))}><i:more-horizontal/><span class="fades">{format!("Show {rest} more")}</span></button> }
            <button id="came-add" class="row rail-one" on:click={press(came::adds)}><i:plus/><span class="fades">"Add source"</span></button>
        </div>
        <div class="rail-part" role="group" aria-label="Kept">
            for it in KEPT, key = it.id {
                <div>{|doc: &mut Document, at| { let on = now.as_ref() == Some(&it.to); one(doc, at, it, on, 0, None) }}</div>
            }
        </div>
    </nav>)
}

/// What is not, or no longer, among what waits to be read.
struct Apart {
    name: &'static str,
    icon: Icon,
    many: u32,
    /// Something stands in it, also when nothing of it counts.
    there: bool,
    on: bool,
    only: Only,
    which: Which,
}

fn aparts(nova: &Nova, page: &Page) -> [Apart; 2] {
    let d = &nova.desk;
    let done = d.done_lately().iter().filter(|it| it.0 >= d.today()).count() as u32;
    let one = |name, icon, many, only, which| Apart {
        name,
        icon,
        many,
        there: many > 0,
        on: page.only == Some(only),
        only,
        which,
    };
    // One that waits for its plan is not at work, and it is found and stopped there.
    let works = one("In progress", Icon::Works, d.busy_now().len() as u32, Only::Works, Which::Open);
    [
        Apart { there: !d.all_at_work().is_empty(), ..works },
        one("Done", Icon::Check, done, Only::Done, Which::Done),
    ]
}

/// The first lines of the menu. One without anything behind it is not there, and nobody knows that of the archive.
pub fn items(nova: &Nova, page: &Page) -> Vec<MenuItem> {
    let has = |it: &Apart| it.there || it.on || matches!(it.only, Only::Done);
    let line = |it: Apart| {
        let does = press(move |n: &mut Nova| came::part(n, it.only, it.which));
        let line = MenuItem::new(it.name).lead(it.icon).checked(it.on).on_click(move |doc| does.now(doc));
        if it.many > 0 { line.sub(it.many.to_string()) } else { line }
    };
    aparts(nova, page).into_iter().filter(has).map(line).collect()
}

/// Which of them shows alone, and the way out of it.
pub fn apart(nova: &Nova, page: &Page) -> Option<(&'static str, Only, Which)> {
    aparts(nova, page).into_iter().find(|it| it.on).map(|it| (it.name, it.only, it.which))
}
