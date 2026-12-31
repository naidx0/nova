//! The small arrow at the tabs: what is open here, at most five that were closed, and a field that finds the older ones.

use nova_desk::{Closed, Open, Show, TabId, View, words};
use nova_model::{Kind, Ms};
use stencil_ui::{Document, Event, Key, NodeId, ScrollBlock, ui};

use super::{SWEEP, stands, sweep, sweeps};
use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{hand, opens, press, taken, typing};
use crate::start::Icon;
use crate::{clock, marks, pages, rove};

const NAME: &str = "All tabs";
/// So many of those that were closed stand there, beside what runs on. Who looks for an older one writes.
const FEW: usize = 5;
/// So many are found with a word.
const MANY: usize = 12;
const ROW: &str = ".all-go";

/// What one looks for.
#[derive(Default)]
struct Typed(String);

/// `under`: what was pressed.
pub fn open(nova: &mut Nova, under: &str) {
    nova.my::<Typed>().0.clear();
    nova.sheet(Under::Below(under.into()), NAME, |_, at, _| Box::new(All { at, begun: false }));
}

struct All {
    at: NodeId,
    /// The keyboard is in it.
    begun: bool,
}

/// Every word of it stands in the name, or in the address of a page.
fn is_meant(nova: &Nova, view: View, name: &str, words: &str) -> bool {
    let address = view.thing().and_then(|it| nova.desk.thing(it)).and_then(|it| match &it.kind {
        Kind::Page { url, .. } => Some(url.to_lowercase()),
        _ => None,
    });
    let name = name.to_lowercase();
    words.split_whitespace().all(|it| name.contains(it) || address.as_ref().is_some_and(|at| at.contains(it)))
}

/// What shows: the open ones in their order, and those that were closed, the last one first.
fn shown<'a>(nova: &'a Nova) -> (Vec<Open<'a>>, Vec<Closed<'a>>) {
    let words = nova.see::<Typed>().0.to_lowercase();
    let mut open = nova.desk.tabs();
    open.retain(|it| is_meant(nova, it.main, it.look.name, &words));
    let mut closed = nova.desk.closed_tabs();
    closed.retain(|it| is_meant(nova, it.main, it.name, &words));
    let runs = closed.iter().take_while(|it| it.runs).count();
    closed.truncate(if words.trim().is_empty() { runs + FEW } else { MANY });
    (open, closed)
}

fn goes_to(nova: &mut Nova, id: TabId) {
    nova.shut();
    nova.act_then_type(|d| d.go_tab(id));
}

/// Without a tab to open again: a terminal that runs on.
fn opens_again(nova: &mut Nova, id: Option<TabId>, main: View) {
    nova.shut();
    nova.act_then_type(|d| match id {
        Some(id) => d.open_closed(id),
        None => d.go(main),
    });
}

/// Another one there has the same name.
fn is_alike(all: &[Open], tab: &Open) -> bool {
    all.iter().filter(|it| it.look.name == tab.look.name).count() > 1
}

/// Its site or its project tells it from the other one.
fn whose(nova: &Nova, all: &[Open], tab: &Open) -> Option<String> {
    pages::whose(nova, tab.main.thing().filter(|_| is_alike(all, tab))?)
}

/// Or when it was used.
fn used(nova: &Nova, all: &[Open], tab: &Open) -> Option<Ms> {
    let it = tab.main.thing().filter(|_| is_alike(all, tab) && whose(nova, all, tab).is_none())?;
    nova.desk.entry(it).map(|it| it.touched)
}

/// Enter in the field takes the first one. The arrows go from the field into the rows and back.
fn keys(doc: &mut Document, ev: &mut Event) {
    if rove::along(doc, ev, ev.current, ROW, [&[Key::Up], &[Key::Down]]) {
        return;
    }
    let types = doc.matches(ev.target, "input");
    match ev.key {
        Some(Key::Down) if types => {
            if let Some(first) = doc.query_all_in(ev.current, ROW).ok().and_then(|it| it.first().copied()) {
                taken(ev);
                rove::goes(doc, first);
            }
        }
        Some(Key::Enter) if types => {
            taken(ev);
            hand(doc, |nova| {
                let (open, closed) = shown(nova);
                match (open.first().map(|it| it.id), closed.first().map(|it| (it.id, it.main))) {
                    _ if nova.see::<Typed>().0.trim().is_empty() => {}
                    (Some(id), _) => goes_to(nova, id),
                    (None, Some((id, main))) => opens_again(nova, id, main),
                    (None, None) => {}
                }
            });
        }
        _ => {}
    }
}

impl Area for All {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let about = |show: &Show| matches!(show, Show::Tabs | Show::List | Show::Thing(_));
        if self.begun && !news.any(about) && !news.own::<pages::Web>() && !news.own::<Typed>() {
            return;
        }
        let (open, closed) = shown(nova);
        // Where the tabs leave no room for the button.
        let goes = if doc.get_element_by_id("sweep").is_none() { sweeps(nova) } else { 0 };
        let swept = if nova.see::<Typed>().0.trim().is_empty() { nova.desk.many_swept() } else { 0 };
        let mut field = NodeId::default();
        ui!(retain doc, self.at =>
            <div class="all-tabs" on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)}>
                <label class="types models-find"><i:search/>
                    <input ref={&mut field} id="tabs-words" class="models-field" placeholder="Find a tab" aria-label="Find a tab" autocomplete="off"
                        on:input={|doc: &mut Document, ev: &mut Event| typing(doc, ev, |n, words| n.my::<Typed>().0 = words)}/>
                </label>
                if !open.is_empty() {
                    <div class="all-open scrolls soft-end">
                        for tab in &open, key = tab.id {
                            <div class="holds-one">
                                <button class="row holds-go all-go" class:on={tab.here} title={tab.look.name} on:click={opens({ let id = tab.id; move |n| goes_to(n, id) })}>
                                    {|doc: &mut Document, at| {
                                        let state = stands(nova, tab);
                                        if marks::looks(state).1.is_some() { marks::small(doc, at, state, marks::view(nova, tab.main)) } else { super::sign(doc, at, nova, tab.main, false) }
                                    }}
                                    <span class="fades">{tab.look.name}</span>
                                    if let Some(whose) = whose(nova, &open, tab) { <span class="all-when">{whose}</span> }
                                    if let Some(then) = used(nova, &open, tab) { <span class="all-when">{|doc: &mut Document, at| clock::brief(doc, at, then)}</span> }
                                </button>
                                if let Some(it) = super::plays(nova, tab) { {|doc: &mut Document, at| super::sound(doc, at, &[it])} }
                                <button class="icon small" title="Close" aria-label={format!("Close {}", tab.look.name)} on:click={press({ let id = tab.id; move |n| n.act(|d| d.close_tab(id)) })}><i:{Icon::X}/></button>
                            </div>
                        }
                    </div>
                }
                if !closed.is_empty() {
                    <p class="all-head">"Closed"</p>
                    if swept > 0 {
                        <button id="bring-back" class="row" on:click={press(|n| { n.shut(); n.act(|d| d.undo_sweep()); })}><i:undo/><span class="fades">{format!("Bring {swept} back")}</span></button>
                    }
                    for tab in &closed, key = format!("{:?}", tab.main) {
                        <button class="row all-go" title={tab.name} on:click={opens({ let (id, main) = (tab.id, tab.main); move |n| opens_again(n, id, main) })}>
                            {|doc: &mut Document, at| super::sign(doc, at, nova, tab.main, false)}
                            <span class="fades">{tab.name}</span>
                            if tab.runs { <span class="all-when">"runs"</span> }
                            if let Some(then) = tab.at.filter(|_| !tab.runs) { <span class="all-when">{|doc: &mut Document, at| {
                                let by_itself = tab.by_itself;
                                clock::tells(doc, at, then, move |ms| if by_itself { format!("by itself, {}", words::ago(ms)) } else { words::ago(ms) })
                            }}</span> }
                        </button>
                    }
                }
                if open.is_empty() && closed.is_empty() { <p class="models-none">"No tab here is called that"</p> }
                if goes > 1 {
                    <button id="sweep-here" class="row all-sweep" on:click={press(|n| { n.shut(); sweep(n); })}><i:sweep/><span class="fades">{SWEEP}</span></button>
                }
            </div>
        );
        if !std::mem::replace(&mut self.begun, true) {
            doc.focus(field);
            if let Some(here) = doc.query_all_in(self.at, ".all-go.on").ok().and_then(|it| it.first().copied()) {
                doc.scroll_into_view(here, ScrollBlock::Nearest);
            }
        }
    }
}
