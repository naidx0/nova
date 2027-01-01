//! The vault: a table of the sites where the person is signed in or has a password kept, and at its side the one that is
//! open. What is known of them, and what may be done, is that of `signed`. No password comes here.

use std::hash::{DefaultHasher, Hash, Hasher};

use nova_desk::{Show, View, words};
use stencil_ui::input::FieldIdentity;
use stencil_ui::{Document, Event, ItemSelection, Key, NodeId, ScrollBlock, Sheet, Tag, sheet, ui};

use super::signed::{self, Line};
use super::{Web, brings, fills, icon, seen};
use crate::areas::Area;
use crate::control::wall;
use crate::float::Under;
use crate::news::News;
use crate::nova::{Nova, now};
use crate::press::{drawn, hand, item, press, soon, taken, typing};
use crate::start::Icon;
use crate::{clock, reach, rove};

pub const SHEET: Sheet = sheet!("vault.css");

const FIND: &str = "vault-find";
const ALL: &str = "vault-all";
const HIGH: f32 = 40.0;
const TODAY: i64 = 24 * 3_600_000;

#[derive(Default)]
pub struct Vault {
    finds: String,
    /// Where nothing is filled in stands at the side.
    fills: bool,
}

/// It comes in front, from wherever one is.
pub fn open(nova: &mut Nova) {
    // It is no sheet that lies over Nova's own talk, so that goes.
    if nova.is_open(reach::NAME) {
        nova.shut();
    }
    nova.act(|d| d.go(View::Vault));
    // The person can have signed out there since, or the site did it.
    signed::look(nova);
}

pub struct Page {
    at: NodeId,
    lines: Vec<Line>,
    /// The list and its rows as they were drawn last.
    stands: Option<(NodeId, Vec<(u64, u64)>)>,
}

impl Page {
    pub fn new(at: NodeId) -> Self {
        Self { at, lines: vec![], stands: None }
    }

    fn bind(&self, doc: &mut Document, list: NodeId, nova: &Nova) {
        doc.bind_item_rows(list, |doc, i, _, old| {
            let host = old.unwrap_or_else(|| doc.create(Tag::Div));
            if let Some(it) = self.lines.get(i) {
                row(doc, host, nova, it);
            }
            host
        });
    }
}

fn key(site: &str) -> (u64, u64) {
    let mut all = DefaultHasher::new();
    site.hash(&mut all);
    (all.finish(), 0)
}

impl Area for Page {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let about = |show: &Show| matches!(show, Show::Tabs | Show::Control | Show::Computers);
        if !news.any(about) && !news.own::<Web>() && !news.own::<Vault>() {
            return;
        }
        if signed::lacks_names(nova) {
            soon(doc, signed::reads_names);
        }
        let its = nova.see::<Vault>();
        self.lines = signed::lines(nova, &its.finds);
        let (finds, none) = (!its.finds.trim().is_empty(), self.lines.is_empty());
        let goes = signed::named(&its.finds).filter(|_| none);
        let empty = none && !finds;
        // One of which nothing is left is no longer open.
        let all = signed::sites(nova);
        let one = signed::open_one(nova).and_then(|open| all.iter().find(|it| it.site == open));
        let side = one.is_some() || its.fills;
        let (mut list, mut field) = (NodeId::default(), NodeId::default());
        ui!(retain doc, self.at =>
            <div class="vault" class:vault-opened={side} role="region" aria-label={words::VAULT} on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)}>
                <div class="vault-table scrolls soft-end"><div class="vault-in">
                    <div class="vault-head">
                        <h2>{words::VAULT}</h2>
                        <div class="vault-find"><i:search/>
                            <input ref={&mut field} id={FIND} autocomplete="off" placeholder="Name or site" aria-label="Find a site, or open one"
                                on:input={|doc: &mut Document, ev: &mut Event| typing(doc, ev, |n, text| n.my::<Vault>().finds = text)}
                                on:keydown={|doc: &mut Document, ev: &mut Event| typed(doc, ev)}/>
                        </div>
                        if !empty { <span>{|doc: &mut Document, at| brings::small(doc, at, nova)}</span> }
                        <button id={ALL} class="icon" title="More" aria-label="More" aria-haspopup="menu" on:click={press(more)}><i:more-horizontal/></button>
                    </div>
                    if let Some(says) = signed::care(nova) { <p class="vault-care">{says}</p> }
                    if !none { <div class="vault-cols"><span>"Site"</span><span class="vault-who">"Signs in as"</span><span class="vault-may">"Agents"</span><span class="vault-last">"Last used"</span></div> }
                    <div ref={&mut list} class="vault-rows" role="group" aria-label="Sites"></div>
                    if empty {
                        <div class="vault-none"><p>"Nothing is in here yet"</p>{|doc: &mut Document, at| brings::button(doc, at, nova)}</div>
                    } else if let Some(name) = goes {
                        <button id="vault-goes" class="row" on:click={press(enters)}><i:{Icon::Globe}/><span class="fades">{format!("Open {name}")}</span></button>
                    } else if none { <p class="vault-quiet" role="status">"Nothing by that name"</p> }
                </div></div>
                if let Some(it) = one {
                    <div class="vault-one scrolls" role="group" aria-label={&it.site}>
                        {|doc: &mut Document, at| head(doc, at, signed::called_at(&it.site), |doc, at| icon::boxes(doc, at, seen(nova).known.icon(&it.address)))}
                        if signed::called_at(&it.site) != it.site { <p class="vault-quiet">{&it.site}</p> }
                        {|doc: &mut Document, at| signed::one(doc, at, nova, it)}
                    </div>
                } else if its.fills {
                    <div class="vault-one scrolls" role="group" aria-label="Where to fill in">
                        {|doc: &mut Document, at| head(doc, at, "Where to fill in", |doc, at| ui!(retain doc, at => <i:{Icon::Key}/>))}
                        {|doc: &mut Document, at| fills::draw(doc, at, nova)}
                    </div>
                }
            </div>
        );
        doc.sync_input_value(field, FieldIdentity::Stable, &its.finds);
        let keys: Vec<_> = self.lines.iter().map(|it| key(&it.site)).collect();
        let now = Some((list, keys));
        if self.stands != now {
            let keys = now.iter().flat_map(|it| it.1.iter().copied());
            doc.sync_items(list, ItemSelection::Widget, keys, |_, _| HIGH);
            doc.set_item_overscan(list, 4);
            self.stands = now;
        }
        self.bind(doc, list, nova);
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        if let Some(list) = self.stands.as_ref().map(|it| it.0).filter(|list| doc.items_pending(*list)) {
            self.bind(doc, list, nova);
        }
    }
}

fn row(doc: &mut Document, at: NodeId, nova: &Nova, it: &Line) -> NodeId {
    let on = signed::open_one(nova) == Some(&it.site);
    let sign = seen(nova).known.icon(&it.address);
    // Of today it is said how long ago, and that goes on.
    let lately = it.last.filter(|at| now() - at < TODAY);
    let before = it.last.filter(|_| lately.is_none());
    let before = before.map(|at| words::capital(&words::day_alone(at, now(), wall())));
    ui!(retain doc, at =>
        <div id={format!("site-{}", it.site)} class="vault-row" class:on={on}>
            <button class="row vault-opens" aria-pressed={on.to_string()} aria-label={&it.heard} on:click={press({ let site = it.site.clone(); move |n| opens(n, &site) })}>
                <span class="vault-of"><i>{|doc: &mut Document, at| icon::boxes(doc, at, sign)}</i><b class="fades">{&it.name}</b></span>
                <span class="vault-who fades">{&it.who}</span>
                <span class="vault-may">{it.may}</span>
                <span class="vault-last">if it.out.is_some() {} else if let Some(then) = lately { {|doc: &mut Document, at| clock::brief(doc, at, then)} } else if let Some(day) = before { {day} }</span>
            </button>
            if let Some(to) = it.out.clone() { <button class="act" aria-label={format!("Sign in to {}", it.site)} on:click={press(move |n| signed::signs_in(n, &to, None))}>"Sign in"</button> }
        </div>
    )
}

fn head(doc: &mut Document, at: NodeId, name: &str, sign: impl Fn(&mut Document, NodeId) -> NodeId) -> NodeId {
    ui!(retain doc, at =>
        <div class="vault-one-head">
            <button class="icon vault-back" title="Back" aria-label="Back" on:click={press(shuts)}><i:arrow-left/></button>
            <i class="vault-sign">{|doc: &mut Document, at| sign(doc, at)}</i>
            <h2 class="fades">{name}</h2>
            <button class="icon vault-closes" title="Close" aria-label="Close" on:click={press(shuts)}><i:x/></button>
        </div>
    )
}

/// The same press again closes it.
fn opens(nova: &mut Nova, site: &str) {
    nova.my::<Vault>().fills = false;
    let again = signed::open_one(nova) == Some(site);
    signed::opens(nova, (!again).then_some(site));
}

/// The keys are again where what was open stands.
fn shuts(nova: &mut Nova) {
    let was = signed::open_one(nova).map(|site| format!("[id='site-{site}'] .vault-opens"));
    nova.my::<Vault>().fills = false;
    signed::opens(nova, None);
    nova.later(move |doc, _| {
        if let Some(row) = was.and_then(|row| drawn(doc, &row)) {
            rove::goes(doc, row);
        }
    });
}

fn more(nova: &mut Nova) {
    let fills = |n: &mut Nova| {
        signed::opens(n, None);
        n.my::<Vault>().fills = true;
    };
    nova.menu(Under::Node(ALL.into()), "More", vec![item(Icon::Key, "Where to fill in", fills)]);
}

/// Enter in the field: the first one that was found, or the site that was typed.
fn enters(nova: &mut Nova) {
    let finds = nova.see::<Vault>().finds.clone();
    if finds.trim().is_empty() {
        return;
    }
    match signed::lines(nova, &finds).into_iter().next() {
        Some(it) => signed::opens(nova, Some(&it.site)),
        None if signed::named(&finds).is_some() => {
            nova.my::<Vault>().finds.clear();
            signed::adds(nova, &finds);
        }
        None => {}
    }
}

fn typed(doc: &mut Document, ev: &mut Event) {
    match ev.key {
        Some(Key::Escape) if !doc.input_value(ev.current).is_empty() => {
            hand(doc, |n| n.my::<Vault>().finds.clear());
        }
        Some(Key::Enter) => hand(doc, enters),
        Some(Key::Down) => goes(doc, 0),
        _ => return,
    }
    taken(ev);
}

/// Up and Down go through the rows, and Escape leaves what is open.
fn keys(doc: &mut Document, ev: &mut Event) {
    if ev.mods.primary || ev.mods.secondary || ev.mods.alt || doc.matches(ev.target, "input, textarea") {
        return;
    }
    if ev.key == Some(Key::Escape) && drawn(doc, ".vault-one").is_some() {
        hand(doc, shuts);
        return taken(ev);
    }
    let Some(list) = doc.closest(ev.target, ".vault-rows") else { return };
    let Some(now) = doc.closest(ev.target, ".vault-rows > div").and_then(|it| doc.item_index(list, it)) else { return };
    match ev.key {
        Some(Key::Down) => goes(doc, now + 1),
        // Above the first one is the field.
        Some(Key::Up) if now == 0 => hand(doc, |n| n.focus_on(FIND, None)),
        Some(Key::Up) => goes(doc, now - 1),
        _ => return,
    }
    taken(ev);
}

/// The keys go to the row at this place, and it comes in sight.
fn goes(doc: &mut Document, to: usize) {
    let Some(list) = drawn(doc, ".vault-rows") else { return };
    let row = doc.item_element(list, to).and_then(|it| doc.query_all_in(it, ".vault-opens").ok()?.first().copied());
    if let Some(row) = row {
        doc.focus(row);
        doc.reveal_item(list, to, ScrollBlock::Nearest);
    }
}
