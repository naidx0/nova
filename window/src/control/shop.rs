//! The page Connections, in a tab as Usage is: at the left what one has, one line each and what needs the person on top, and at
//! the right what one could add. One of them pressed opens at the right, in the place of the shop. Which rows there are and how
//! each stands is `nova_desk::connected`, and what a press does is `connected` and `connect`.

use nova_desk::adds::Step;
use nova_desk::connected::{Does, Row, Stands};
use nova_desk::{Desk, works};
use stencil_ui::{Document, NodeId, Sheet, sheet, ui};

use super::connected::{self, Mark, act, id_of};
use super::{At, Page, change, connect, open as settings_open};
use crate::nova::Nova;
use crate::pages::extensions;
use crate::press::{Press, press};
use crate::signs::boxed::{Of, boxed, sign_of};
use crate::start::Icon;
use crate::{devices, first};

pub const SHEET: Sheet = sheet!("shop.css");

/// So many stand there until one wants them all: three rows of three.
const FEW: usize = 9;

/// One that the person has, and how it stands.
struct Has {
    row: Row,
    it: Stands,
}

impl Has {
    fn needs(&self) -> bool {
        self.it.bad && self.it.does.is_some()
    }

    /// An agent that is not on this computer is something to add, and so is a phone.
    fn is_offer(&self) -> bool {
        let brings = matches!(self.it.does, Some((_, Does::Run(_) | Does::Page(_) | Does::Program(_) | Does::Back(_))));
        self.row == Row::Offer || self.it.idle && brings && matches!(self.row, Row::Agent(_) | Row::Theirs { .. })
    }
}

fn all(d: &Desk, page: &Page) -> Vec<Has> {
    let rows = page.connected.rows().iter().copied().filter(|row| connected::plugin_of(d, *row).is_none());
    rows.map(|row| Has { row, it: page.connected.stands(d, row) }).collect()
}

/// As people call it.
fn name(d: &Desk, has: &Has) -> String {
    let mailbox = matches!(has.row, Row::Server(id) if d.server(id).is_some_and(|it| it.reach.mailbox().is_some()));
    connected::known(d, has.row).filter(|_| !mailbox).map_or_else(|| has.it.title.clone(), |it| it.name.into())
}

/// At the end of its line stands only what is not usual: where it works, when that is not everywhere, and that one begins with it.
fn unusual(d: &Desk, page: &Page, has: &Has) -> String {
    let good = !has.it.bad && !has.it.idle;
    let place = page.connected.place(d, has.row);
    if let Some(at) = place.needs.filter(|_| place.at == works::Where::There) {
        return format!("Through {}", d.nick(at));
    }
    match has.row {
        Row::Server(id) if good => d.server(id).map(|it| connected::reach(d, it)).unwrap_or_default(),
        Row::Agent(at) if good && connected::begins(d, at) => "Default agent".into(),
        Row::This => "This one".into(),
        _ if has.it.idle => connected::seen(&has.it.about),
        _ => String::new(),
    }
}

fn mark(doc: &mut Document, at: NodeId, d: &Desk, row: Row) -> NodeId {
    match connected::picture(d, row, connected::known(d, row)) {
        Mark::Is(of, icon) => sign_of(doc, at, of, icon),
        Mark::Waits | Mark::Nothing => at,
    }
}

/// One that needs the person, with its one press.
fn need(doc: &mut Document, at: NodeId, nova: &Nova, has: &Has) -> NodeId {
    let (d, row) = (&nova.desk, has.row);
    let Some((words, does)) = has.it.does.clone() else { return at };
    // What is missing says the press already, and by the name that one gets it under.
    let about = words.strip_prefix("Get ").map_or_else(|| connected::seen(&has.it.about), |it| format!("Needs {it}"));
    let name = name(d, has);
    let signs = !matches!(does, Does::Page(_) | Does::Look);
    ui!(retain doc, at =>
        <div class="shop-need" role="group" aria-label={format!("{name}, {about}, needs you")}>
            <i class="shop-sign">{|doc: &mut Document, at| mark(doc, at, d, row)}</i>
            <button id={id_of(row)} class="shop-what" on:click={opens(row)}><b class="fades">{&name}</b><span class="fades" class:asks={signs}>{&about}</span></button>
            <button id={format!("does-{}", id_of(row))} class="act" on:click={press(move |n| act(n, row, &does))}>{words}</button>
        </div>
    )
}

fn opens(row: Row) -> Press {
    press(move |n| change(n, |page, _| (page.at, page.open) = (Some(At::Connected(row)), Some(At::Connected(row)))))
}

fn line(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, has: &Has) -> NodeId {
    let (d, row) = (&nova.desk, has.row);
    let (name, end) = (name(d, has), unusual(d, page, has));
    let on = page.open == Some(At::Connected(row));
    ui!(retain doc, at =>
        <button id={id_of(row)} class="shop-line" class:on={on} class:off={has.it.idle} aria-pressed={on.to_string()} on:click={opens(row)}>
            <i class="shop-sign">{|doc: &mut Document, at| mark(doc, at, d, row)}</i><b class="fades">{&name}</b>
            if !end.is_empty() { <span class="shop-end">{&end}</span> }
        </button>
    )
}

fn yours(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let all: Vec<_> = all(&nova.desk, page).into_iter().filter(|it| !it.is_offer()).collect();
    let (needs, has): (Vec<_>, Vec<_>) = all.into_iter().partition(Has::needs);
    let every = page.connected.sum(&nova.desk).is_some_and(|it| it.lacks.len() > 1);
    let skills = page.skills.many();
    let of = |n: usize| has.iter().filter(move |it| it.row.group() == n).collect::<Vec<_>>();
    let groups = [("Services", of(0)), ("Agents", of(1)), ("Computers", of(2))];
    let plugins = works::plugins(&nova.desk);
    let browser = extensions::has(nova);
    ui!(retain doc, at =>
        <div class="shop-yours-in">
            if !needs.is_empty() {
                <section class="shop-needs" aria-label="Needs you">
                    <div class="shop-needs-head"><h3>"Needs you"</h3>if every { <button id="sign-in-all" class="act main" on:click={press(first::round::all)}>"Sign in to all"</button> }</div>
                    for it in needs.iter(), key = id_of(it.row) { <div>{|doc: &mut Document, at| need(doc, at, nova, it)}</div> }
                </section>
            }
            if skills > 0 { <div class="shop-skills"><b>"Skills"</b><span class="digits">{skills.to_string()}</span></div> }
            for (head, all) in groups.iter().filter(|it| !it.1.is_empty() || it.0 == "Services" && !plugins.is_empty()), key = *head {
                <div role="group" aria-label={*head}>
                    <h3 class="shop-head">{*head}</h3>
                    for it in all.iter(), key = id_of(it.row) { <div>{|doc: &mut Document, at| line(doc, at, nova, page, it)}</div> }
                    if *head == "Services" {
                        for it in plugins.iter(), key = it.id.to_string() {
                            <div class="shop-line"><i class="shop-sign">{|doc: &mut Document, at| boxed(doc, at, Of::Agents, Icon::Puzzle)}</i><b class="fades">{&it.name}</b></div>
                        }
                    }
                </div>
            }
            if !browser.is_empty() {
                <div role="group" aria-label="Browser">
                    <h3 class="shop-head">"Browser"</h3>
                    for (name, on) in browser.iter(), key = name.clone() {
                        <div class="shop-line" class:off={!on}><i class="shop-sign">{|doc: &mut Document, at| boxed(doc, at, Of::Agents, Icon::Puzzle)}</i><b class="fades">{name}</b>if !on { <span class="shop-end">"Off"</span> }</div>
                    }
                </div>
            }
        </div>
    )
}

/// One that could be added: its sign, its name and two or three words. Those of the last part say it all with their name.
fn offer(doc: &mut Document, at: NodeId, id: &str, sign: Icon, words: (&str, &str), does: Press) -> NodeId {
    let (name, what) = words;
    ui!(retain doc, at =>
        <button id={id} class="shop-one" class:plain={what.is_empty()} on:click={does}>
            <i class="shop-sign"><i:{sign}/></i>
            <span class="shop-what"><b class="fades">{name}</b>if !what.is_empty() { <span class="fades">{what}</span> }</span>
        </button>
    )
}

type Else = (&'static str, Icon, &'static str, fn(&mut Nova));

/// What no list has.
fn others(nova: &Nova) -> Vec<Else> {
    let mut all: Vec<Else> = vec![
        ("add-skills", Icon::Folder, "Skills from a folder", connect::plugin_folder),
        ("add-mailbox", Icon::Inbox, "A mailbox", |n| connected::show(n, Step::Mailbox)),
        ("add-agent", Icon::Cell, "An agent", |n| settings_open(n, super::List::Connected)),
        ("add-device", Icon::Macbook, "A computer", |n| devices::offer(n, None)),
        ("add-meetings", Icon::Mic, "A folder of meetings", super::came::adds_meetings),
        ("setup-here", Icon::Globe, "From another browser", crate::pages::setup),
    ];
    if extensions::more(nova) {
        all.push(("extension-file", Icon::Puzzle, "An extension from a file", extensions::chooses));
    }
    all
}

fn shop(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    // While one types, what fits stands under the field.
    let quiet = page.plugs.words.trim().is_empty();
    let all = connect::free(&nova.desk, "");
    let many = all.len();
    let shown = if page.plugs.every || many <= FEW + 1 { many } else { FEW };
    let pages = extensions::offered(nova);
    ui!(retain doc, at =>
        <div class="shop-in">
            <h2>"What do you work with?"</h2>
            <div class="shop-field">{|doc: &mut Document, at| connect::draw(doc, at, nova, page, None)}</div>
            if quiet {
                <div class="shop-grid" role="group" aria-label="Services">
                    for it in all.iter().copied().take(shown), key = it.key {
                        <div>{|doc: &mut Document, at| offer(doc, at, &format!("connect-{}", it.key), connect::mark(it), (it.name, it.what), press(move |n| connect::one(n, it)))}</div>
                    }
                </div>
                if shown < many { <button id="shop-every" class="act bare need-quiet" on:click={press(|n| change(n, |page, _| page.plugs.every = true))}>{format!("Show all {many}")}</button> }
                if !pages.is_empty() {
                    <h3>"Passwords and pages"</h3>
                    <div class="shop-grid" role="group" aria-label="Passwords and pages">
                        for (name, what, comes) in pages.iter().copied(), key = name {
                            <div>{|doc: &mut Document, at| offer(doc, at, &format!("add-{}", name.to_lowercase().replace(' ', "-")), Icon::Puzzle, (name, if comes { "On its way" } else { what }), press(move |n| extensions::asks(n, name)))}</div>
                        }
                    </div>
                }
                <h3>"Something else"</h3>
                <div class="shop-grid" role="group" aria-label="Something else">
                    for (id, sign, name, does) in others(nova), key = id {
                        <div>{|doc: &mut Document, at| offer(doc, at, id, sign, (name, ""), press(does))}</div>
                    }
                </div>
            }
        </div>
    )
}

/// One of them in the place of the shop, with all that one can do about it.
fn opened(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, has: &Has) -> NodeId {
    let (d, row) = (&nova.desk, has.row);
    let known = connected::known(d, row);
    let (name, about) = (name(d, has), connected::seen(&has.it.about));
    let what = known.map_or("", |it| it.what);
    let line = [what, &about].into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(". ");
    ui!(retain doc, at =>
        <div class="shop-in shop-open">
            <div><button id="shop-back" class="act bare need-quiet" on:click={press(|n| change(n, |page, _| page.open = None))}><i:chevron-right/>"Add more"</button></div>
            <div class="shop-of"><i class="shop-sign">{|doc: &mut Document, at| mark(doc, at, d, row)}</i><span class="shop-what"><h2>{&name}</h2><span>{&line}</span></span>
                if let Some((words, does)) = has.it.does.clone() { <button id={format!("does-open-{}", id_of(row))} class="act" class:main={has.it.bad} on:click={press(move |n| act(n, row, &does))}>{words}</button> }
            </div>
            <div class="shop-more">{|doc: &mut Document, at| connected::more(doc, at, nova, page, row, &has.it)}</div>
        </div>
    )
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) {
    let open = page.open.and_then(|at| if let At::Connected(row) = at { Some(row) } else { None });
    let open = open.map(|row| Has { row, it: page.connected.stands(&nova.desk, row) });
    let adds = page.plugs.adds || open.is_some();
    let key = open.as_ref().map_or("shop".to_owned(), |it| id_of(it.row));
    ui!(retain doc, at =>
        <div class="shop" class:adds={adds} tabindex="-1" role="region" aria-label="Connections">
            <div class="shop-yours scrolls soft-end">
                <div class="shop-top"><h2>"Yours"</h2><button id="shop-add" class="act" on:click={press(|n| change(n, |page, _| page.plugs.adds = true))}><i:plus/>"Add"</button></div>
                {|doc: &mut Document, at| yours(doc, at, nova, page)}
            </div>
            <div class="shop-side scrolls soft-end">
                <div class="shop-top"><button id="shop-yours" class="act bare need-quiet" on:click={press(|n| change(n, |page, _| (page.plugs.adds, page.open) = (false, None)))}><i:chevron-right/>"Yours"</button></div>
                for one in [&open], key = key.clone() {
                    <div>{|doc: &mut Document, at| match one { Some(has) => opened(doc, at, nova, page, has), None => shop(doc, at, nova, page) }}</div>
                }
            </div>
        </div>
    );
}
