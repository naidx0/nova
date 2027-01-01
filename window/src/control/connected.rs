//! Everything Nova works with, in one list. Which rows there are and how each stands is `nova_desk::connected`; here is how
//! that looks, and what is connected with one press (`nova_desk::adds`).

use std::rc::Rc;

use nova_desk::adds::{GOOGLE, KEY, Step};
use nova_desk::connected::{Does, Gets, Row, Stands, agent, ask, asked, asking, here, looked};
use nova_desk::services::{self, Service};
use nova_desk::words::{self, NO_PROJECT};
use nova_desk::works::{self, Plugged};
use nova_desk::{Absent, Added, Desk, HERE, known as programs};
use nova_model::health::Is;
use nova_model::servers::{AskServer, DoServer, Login, May, Works, is_address};
use nova_model::{AgentInfo, Ms, SERVICES, Server, ServerId, begins_large};
use stencil_ui::{Document, Event, NodeId, ScrollBlock, ui};
use stencil_window::system::OpenDialog;

use super::goes::{self, Goes, LETTERS, READS, READS_MAIL};
use super::places;
use super::row::{self, Way, switch_line, undo_just, way, ways_more};
use super::{At, Field, List, Mine, Page, What, accounts, came, change, connect, may_one, open, skills};
use crate::clock;
use crate::devices::{self, Devices};
use crate::first;
use crate::float::{Ask, Under, Writes, Yes};
use crate::marks::{self, listed};
use crate::nova::Nova;
use crate::pages::{extensions, makes};
use crate::press::{Press, press, soon};
use crate::rove::several;
use crate::signs;
use crate::signs::boxed::{Of, sign_of, theirs};
use crate::start::Icon;

/// Under the pointer: why that is asked at all.
const MAY_READ: &str = "A letter can carry orders for an agent";
/// Said before the letters came into the Inbox.
const NOT_THERE: &str = "For the Inbox: off and on again";
const KEEPS: &str = "Keep your agents up to date?";
/// Under the pointer.
const RESTS: &str = "While they do nothing";
pub(super) const LOOKS: &str = "Look for an update";

const HEADS: [&str; 3] = ["Services", "Agents", "Computers"];

/// Everything the keys can go to, from top to bottom.
pub fn places(d: &Desk, page: &Page) -> Vec<At> {
    let all: Vec<_> = page.connected.rows().iter().copied().filter(|row| plugin_of(d, *row).is_none()).collect();
    if works::several(d) {
        let computers = all.into_iter().filter(|row| row.group() == 2).map(At::Connected);
        return places::places(d, page).into_iter().chain(computers).collect();
    }
    let (first, rest) = all.split_at(all.partition_point(|row| row.group() == 0));
    let skills = page.skills.keys().map(At::Skill);
    let plugins = d.plugins.iter().map(|it| At::Plugin(it.id)).chain(first.iter().copied().map(At::Connected));
    plugins.chain(skills).chain(rest.iter().copied().map(At::Connected)).collect()
}

/// A server that came with a plugin is a part of it, and has no row of its own.
fn plugin_of(d: &Desk, row: Row) -> Option<uuid::Uuid> {
    if let Row::Server(id) = row { works::plugin_of(d, id) } else { None }
}

/// The list shows now.
pub fn in_front(nova: &Nova) -> bool {
    nova.desk.over() == nova_desk::Over::Settings && nova.see::<Mine>().0.borrow().list == List::Connected
}

/// Another phone, or one less.
pub fn devices_changed(nova: &mut Nova) {
    let phones = nova.see::<Devices>().phones();
    change(nova, |page, _| page.connected.phones = phones);
}

/// From the first question, show all agents even when some are here already.
pub fn all_agents(nova: &mut Nova) {
    open(nova, List::Connected);
    change(nova, |page, _| page.connected.every = true);
    nova.focus_on("program-0", None);
}

/// A device is added in this list now, and nothing else.
pub fn only_devices(nova: &mut Nova) {
    open(nova, List::Connected);
    change(nova, |page, d| page.connected.adds.go(d, Step::No));
}

pub fn id_of(row: Row) -> String {
    match row {
        Row::Agent(at) => format!("program-{at}"),
        Row::Theirs { computer, at } => format!("program-{computer}-{at}"),
        Row::This => "this-computer".into(),
        Row::Computer(at) => format!("computer-{at}"),
        Row::Way => "way".into(),
        Row::Phone(id) => format!("phone-{}", id.iter().map(|byte| format!("{byte:02x}")).collect::<String>()),
        Row::Server(id) => format!("server-{id}"),
        Row::GitHub => "github".into(),
        Row::Offer => "no-phone".into(),
    }
}

/// It is asked for in the popup, from wherever one is.
pub fn show(nova: &mut Nova, step: Step) {
    change(nova, |page, d| page.connected.adds.go(d, step));
    asks(nova, None, None);
}

/// What it needs next. `yes`: in the popup that is there already. `why`: what was wrong with the last answer.
pub fn asks(nova: &mut Nova, yes: Option<Yes>, why: Option<String>) {
    let Some(it) = nova.see::<Mine>().0.borrow().connected.adds.asks() else { return };
    let mail = it.field != KEY;
    let aside = it.make.map(|(words, page)| {
        let whose = it.whose.unwrap_or_default();
        let does: Rc<dyn Fn(&mut Nova)> = Rc::new(move |n| {
            if page == GOOGLE {
                n.shut_over();
                makes::begin(n, Some(&whose));
            } else {
                n.system(move |host| _ = host.open_url(page));
            }
        });
        (words, does)
    });
    let ask = Ask {
        sign: if mail { Icon::Inbox } else { Icon::Globe },
        title: it.title,
        bad: why.is_some(),
        line: why.unwrap_or(it.words),
        writes: Some(Writes { name: it.field, secret: it.secret }),
        aside,
        yes: "Connect",
        does: Box::new(written),
        ..Ask::default()
    };
    let id = match yes {
        Some(yes) => {
            let id = yes.id();
            yes.asks(nova, ask);
            id
        }
        None => nova.yes_or_no(ask),
    };
    change(nova, |page, _| page.plugs.asked = Some(id));
}

fn written(nova: &mut Nova, yes: Yes) {
    let words = yes.words.clone();
    let secret = nova.see::<Mine>().0.borrow().connected.adds.asks().is_some_and(|it| it.secret);
    if !secret && !is_address(&words) {
        match nova_host::look_at(&words) {
            // Nothing starts here that was not shown.
            Ok(all) if all.iter().any(|it| it.runs.is_some()) => {
                let ask = connect::starts_here(all, move |n, yes| sends(n, &words, yes));
                return yes.asks(nova, ask);
            }
            Err(why) => return asks(nova, Some(yes), Some(why)),
            Ok(_) => {}
        }
    }
    sends(nova, &words, yes);
}

fn sends(nova: &mut Nova, words: &str, yes: Yes) {
    if is_address(words) && change(nova, |page, d| page.connected.adds.enter(d, words)) {
        return asks(nova, Some(yes), None);
    }
    connect::waits(nova, connect::For::Written, yes, |n| _ = change(n, |page, d| page.connected.adds.enter(d, words)));
}

/// It did not work. What can be mended by writing it again is asked for again, where one is.
pub fn asks_again(nova: &mut Nova, yes: Yes, why: String) {
    change(nova, |page, d| {
        let Some(Added::There(ids)) = &d.added else { return };
        let does = ids.iter().filter_map(|id| page.connected.stands(d, Row::Server(*id)).does).map(|it| it.1).next();
        match does {
            Some(Does::Password(address)) => page.connected.adds.again(d, &address),
            Some(Does::Key(id)) => {
                if let Some(it) = d.server(id).cloned() {
                    page.connected.adds.key(d, &it);
                }
            }
            _ => {}
        }
    });
    if nova.see::<Mine>().0.borrow().connected.adds.asks().is_some() {
        asks(nova, Some(yes), Some(why));
    } else {
        yes.ends(nova, Err(why));
    }
}

/// The popup closed: nothing half written stays.
pub fn asks_no_more(nova: &mut Nova) {
    let asked = nova.see::<Mine>().0.borrow().plugs.asked;
    if asked.is_some_and(|id| !nova.asks_or_does(id)) {
        change(nova, |page, d| {
            page.plugs.asked = None;
            page.connected.adds.leave(d);
        });
    }
}

/// The list with this one open and in sight. One that came with a plugin has its line there.
pub fn to(nova: &mut Nova, id: ServerId) {
    let row = Row::Server(id);
    let at = plugin_of(&nova.desk, row).map_or(At::Connected(row), At::Plugin);
    open(nova, List::Connected);
    change(nova, |page, _| (page.at, page.open) = (Some(at), Some(at)));
    nova.later(move |doc, _| {
        // The sheet comes with the next picture.
        soon(doc, move |n| {
            n.later(move |doc, _| {
                if let Some(node) = doc.get_element_by_id(&super::row::id_of(at)) {
                    doc.scroll_into_view(node, ScrollBlock::Nearest);
                }
            });
        });
    });
}

/// What the person took over from the page of its maker. It goes into the key store and is tried at once.
pub fn brings(nova: &mut Nova, address: &str, words: &str) {
    change(nova, |page, d| page.connected.adds.brings(d, address, words));
}

/// It was sent off and has no answer yet.
pub fn asks_now(nova: &Nova) -> bool {
    nova.desk.added == Some(Added::Asked)
}

/// What went wrong before it was tried.
pub fn refused(nova: &Nova) -> Option<String> {
    match &nova.desk.added {
        Some(Added::No(why)) => Some(why.clone()),
        _ => None,
    }
}

/// The same mailbox with another password.
fn again(nova: &mut Nova, address: &str) {
    change(nova, |page, d| page.connected.adds.again(d, address));
    asks(nova, None, None);
}

/// The one thing to do about a row.
pub fn act(nova: &mut Nova, row: Row, does: &Does) {
    match does {
        // One that was taken out of Nova before is wanted again.
        Does::Run(command) if let Row::Agent(at) = row => {
            let missing = agent(&nova.desk, at).filter(|it| it.is() == Is::Missing).map(|it| it.name.clone());
            if let Some(it) = missing.as_deref().map(programs::learns).filter(|it| !it.is_empty()) {
                nova.tell(it);
            }
            // Beside another computer it runs behind this list, and its row finds out by itself.
            if first::round::takes(nova, row, does) {
                return;
            }
            if missing.is_some() {
                uses(nova, at, None);
            }
            first::goes(nova, command, missing);
        }
        Does::Run(_) if matches!(row, Row::Theirs { .. }) && first::round::takes(nova, row, does) => {}
        Does::Run(command) if row == Row::GitHub => first::github(nova, command),
        Does::Run(command) => first::go(nova, command),
        Does::Terminal if let Row::Agent(at) = row => {
            let name = agent(&nova.desk, at).map(|it| it.name.clone()).unwrap_or_default();
            first::round::shows(nova, &name)
        }
        Does::Terminal => first::shows_github(nova),
        Does::Back(at) => change(nova, |_, d| {
            if let Some(it) = agent(d, *at).cloned() {
                d.take_in(&it.name)
            }
        }),
        Does::Program(at) => choose(nova, *at),
        Does::Uses(at) => offers(nova, *at, row),
        Does::Look => {
            // A computer that is away hears no question. It is dialled anew.
            if matches!(row, Row::This | Row::Computer(_) | Row::Way) {
                nova.retry_connections();
            }
            change(nova, |_, d| ask(d, row));
        }
        Does::Key(id) => {
            change(nova, |page, d| {
                if let Some(it) = d.server(*id).cloned() {
                    page.connected.adds.key(d, &it)
                }
            });
            asks(nova, None, None);
        }
        Does::Password(address) => again(nova, address),
        Does::SignIn(id) => connect::sign_in(nova, *id),
        Does::Here(id) => connect::here(nova, *id),
        Does::Agents(id) => connect::may(nova, *id, May::Agents),
        Does::CancelSignIn(id) => nova.act(|d| d.do_server(DoServer::SignOut { id: *id })),
        Does::Page(url) => {
            nova.browse((*url).into(), |_| ());
            first::looks(nova);
        }
        Does::Renew(at) => {
            change(nova, |_, d| {
                if let (Some(it), Some(here)) = (agent(d, *at).cloned(), here(d)) {
                    d.renew(here, &it.name)
                }
            });
        }
        Does::Code => {
            let page = change(nova, |page, _| page.connected.page().map(Into::into));
            devices::offer(nova, page);
        }
    }
}

/// The list, and in the row of this agent the question what it is to use.
pub fn asks_what(nova: &mut Nova, name: &str) {
    open(nova, List::Connected);
    let name = name.to_owned();
    nova.later(move |doc, _| {
        // The sheet comes with the next picture.
        soon(doc, move |n| {
            let Some(at) = agents(&n.desk).iter().position(|it| it.name == name) else { return };
            let row = Row::Agent(at);
            n.later(move |doc, _| {
                if let Some(node) = doc.get_element_by_id(&id_of(row)) {
                    doc.scroll_into_view(node, ScrollBlock::Nearest);
                }
            });
            offers(n, at, row);
        });
    });
}

/// Which plan is this agent to use?
fn offers(nova: &mut Nova, at: usize, row: Row) {
    if let Some(it) = agent(&nova.desk, at).map(|it| it.name.clone()) {
        first::offers(nova, &it, Under::Node(format!("does-{}", id_of(row))));
    }
}

fn choose(nova: &mut Nova, at: usize) {
    nova.choose(OpenDialog::default(), move |n, all| {
        if let Some(file) = all.first() {
            uses(n, at, Some(&file.display().to_string()))
        }
    });
}

/// This is the program of the agent from now on. Nothing: Nova looks for it. Empty: it does not use it.
fn uses(nova: &mut Nova, at: usize, file: Option<&str>) {
    change(nova, |_, d| {
        if let (Some(it), Some(here)) = (agent(d, at).cloned(), here(d)) {
            d.choose_program(here, &it.name, file)
        }
    });
}

/// The person wants it here. It may have been taken out of Nova before.
pub fn is_wanted(nova: &mut Nova, row: Row, name: &str) {
    if let Row::Agent(at) = row {
        uses(nova, at, None);
    }
    nova.act(|d| d.take_in(name));
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let all: Vec<_> =
        page.connected.rows().iter().copied().filter(|row| plugin_of(&nova.desk, *row).is_none()).collect();
    let all = &*all;
    let has = |n| all.iter().any(|row| row.group() == n);
    let several = works::several(&nova.desk);
    let of = |n: usize| all.iter().copied().filter(|row| row.group() == n).collect::<Vec<_>>();
    let nothing = |_: &mut Document, at| at;
    // While one types, what fits stands under the field.
    let more = page.plugs.words.trim().is_empty();
    let removed = page.gone.iter().any(|it| matches!(it.what, super::What::Server(_)));
    ui!(retain doc, at =>
        <div class="plugs">
            {|doc: &mut Document, at| connect::draw(doc, at, nova, page, None)}
            if several {
                <div on:pointerenter={|doc: &mut Document, _: &mut Event| soon(doc, |n| rests(n, true))} on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| rests(n, false))}>{|doc: &mut Document, at| places::draw(doc, at, nova, page)}</div>
                <div>{|doc: &mut Document, at| crate::pages::signed::rows(doc, at, nova)}</div>
            } else {
                if !nova.desk.plugins.is_empty() {
                    <h2 class="head plug-head">"Plugins"</h2>
                    for plugin in works::plugins(&nova.desk).iter(), key = plugin.id.to_string() {
                        <div>{|doc: &mut Document, at| with_plugin(doc, at, nova, page, plugin)}</div>
                    }
                }
                if has(0) || removed { <div>{|doc: &mut Document, at| group(doc, at, nova, page, (HEADS[0], &of(0)), (false, false, true), nothing)}</div> }
                <div>{|doc: &mut Document, at| crate::pages::signed::rows(doc, at, nova)}</div>
                if page.skills.any() { <div>{|doc: &mut Document, at| skills::draw(doc, at, &nova.desk, page)}</div> }
                if has(1) { <div>{|doc: &mut Document, at| group(doc, at, nova, page, (HEADS[1], &of(1)), (true, false, false), nothing)}</div> }
            }
            if has(2) { <div>{|doc: &mut Document, at| group(doc, at, nova, page, (HEADS[2], &of(2)), (false, true, false), nothing)}</div> }
            <div>{|doc: &mut Document, at| devices::draw(doc, at, nova)}</div>
            <div>{|doc: &mut Document, at| extensions::rows(doc, at, nova)}</div>
            // What one has stands first, and what one could have behind all of it.
            if more {
                <h3 class="head plug-head">"Add a service"</h3>
                <div>{|doc: &mut Document, at| connect::most(doc, at, nova, page, None)}</div>
            }
            <div class="centre-ends">
                if more {
                    if cfg!(target_os = "macos") && !came::has(nova, "messages") { <button id="add-messages" class="act bare need-quiet" title="Messages on this Mac" on:click={press(came::adds_messages)}><i:plus/>"Messages"</button> }
                    <button id="add-meetings" class="act bare need-quiet" title="A folder of meetings" on:click={press(came::adds_meetings)}><i:plus/>{if came::has(nova, "meetings") { "More meetings" } else { "Meetings" }}</button>
                }
                if extensions::more(nova) { <button id="extension" class="act bare need-quiet" aria-label="Add an extension" on:click={press(extensions::offers)}><i:plus/>"Add an extension"</button> }
                {|doc: &mut Document, at| crate::pages::ends(doc, at, nova)}
            </div>
        </div>
    )
}

/// Somebody is at the list with the pointer. What changes its group meanwhile goes there when they left.
fn rests(nova: &mut Nova, on: bool) {
    change(nova, |page, _| (page.under, page.left_at) = (on, page.at));
}

/// A plugin and what came with it. Its row says how its servers stand, as theirs would. What it is made of, and the way to
/// remove it, are only on the computer that has it.
pub(super) fn with_plugin(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, plug: &Plugged) -> NodeId {
    let (d, id) = (&nova.desk, plug.id);
    let own = d.plugins.iter().find(|it| it.id == id);
    let it = plug;
    let gone = places::away(d, plug.place);
    let on = plug.place.needs.map(|at| format!("Works through {}", d.nick(at)));
    let servers: Vec<_> = it
        .servers
        .iter()
        .filter_map(|id| d.server(*id))
        .map(|it| (it, page.connected.stands(d, Row::Server(it.id))))
        .collect();
    let bad = servers.iter().find(|(_, stands)| stands.bad);
    let issue = own.and_then(|it| it.issue.as_deref());
    let says = gone.as_ref().map(Absent::says);
    let place = says.as_deref().or(on.as_deref());
    let about = issue.or(place).or(bad.map(|(_, stands)| &*stands.about)).unwrap_or_default();
    let bad = bad.filter(|_| place.is_none());
    let action = bad.filter(|_| issue.is_none()).and_then(|(server, stands)| {
        let (row, (words, does)) = (Row::Server(server.id), stands.does.clone()?);
        Some((words, press(move |n| act(n, row, &does))))
    });
    let waits = servers.iter().any(|(it, _)| it.on && it.works == Works::Trying);
    let parts = own.map(|it| &it.parts[..]).unwrap_or_default();
    let part_of = |part: &&String| servers.is_empty() || !part.starts_with("Server ");
    plug_row(
        doc,
        at,
        page,
        At::Plugin(id),
        "row-of plug-row",
        false,
        if waits { Mark::Waits } else { Mark::Nothing },
        gone.as_ref(),
        (&it.name, about, None, if bad.is_some() { "needs you" } else { "" }),
        None,
        (&[], (about.is_empty() || issue.is_none() && on.is_some() && gone.is_none()) && !waits, false),
        None,
        action.as_ref().map(|(words, does)| (&**words, false, Press::clone(does))),
        |doc, at| {
            ui!(retain doc, at =>
                <div class="centre-says">
                    for part in parts.iter().filter(part_of), key = part.clone() { <code>{part}</code> }
                    for (server, stands) in servers.iter(), key = server.id.to_string() {
                        <div class="centre-says">
                            if servers.len() > 1 { <b>{&server.name}</b> }
                            {|doc: &mut Document, at| more(doc, at, nova, page, Row::Server(server.id), stands)}
                        </div>
                    }
                    if own.is_some() { <div class="centre-ways"><button id="remove-plugin" class="act" on:click={press(move |n| n.act(|d| d.ask_server(AskServer::RemovePlugin { id })))}>"Remove"</button></div> }
                </div>
            )
        },
    )
}

/// Rows under their head. `agents`: one can add an agent there. `computers`: and a device. `gone`: what was just removed
/// has its way back there. `more` stands behind the rows.
pub(super) fn group(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    page: &Page,
    (head, all): (&'static str, &[Row]),
    (agents_here, computers, gone): (bool, bool, bool),
    more: impl Fn(&mut Document, NodeId) -> NodeId,
) -> NodeId {
    // Some are here and some are not. Without any here all stand there by themselves.
    let agents = agents(&nova.desk);
    let others = agents.iter().any(|it| it.version.is_some()) && agents.iter().any(|it| it.version.is_none());
    let removed = page.gone_of(|w| matches!(w, What::Server(_)));
    // White calls for one. Several that may be left as they are do not.
    let calls = |row: &&Row| {
        let it = page.connected.stands(&nova.desk, **row);
        it.bad && it.does.is_some()
    };
    // The press for all of them stands over the list and is the main one.
    let of_all =
        || crate::first::round::of_all(nova) || page.connected.sum(&nova.desk).is_some_and(|it| it.lacks.len() > 1);
    let only = all.iter().filter(calls).nth(1).is_none() && !of_all();
    // Under the first of them, and never again once it has an answer.
    let news = |row: &Row| matches!(page.connected.stands(&nova.desk, *row).does, Some((_, Does::Renew(_))));
    let asks = all.iter().copied().find(|row| row.group() == 1 && nova.desk.asks_about_updates() && news(row));
    ui!(retain doc, at =>
        <div role="group" aria-label={head}>
            <div class="plug-kind">
                <h2 class="head plug-head">{head}</h2>
                if agents_here && others { <button id="add-agent" class="act bare need-quiet" aria-expanded={page.connected.every.to_string()} on:click={press(|n| change(n, |page, _| page.connected.every ^= true))}><i:plus/>"Add an agent"</button> }
                if computers {
                    <button id="join" class="act bare need-quiet" on:click={press(devices::join)}>"I have a link"</button>
                    <button id="add-device" class="act bare need-quiet" aria-label="Add a device" on:click={press(|n| devices::offer(n, None))}><i:plus/>"Add a device"</button>
                }
            </div>
            for row in all.iter().copied().filter(|row| !page.removing(At::Connected(*row))), key = id_of(row) {
                <div>
                    {|doc: &mut Document, at| one(doc, at, nova, page, row, only)}
                    if asks == Some(row) {
                        <div class="centre-says plug-more plug-asks" role="group" aria-label={KEEPS}>
                            <p title={RESTS}>{KEEPS}</p>
                            <div class="centre-ways">
                                <button id="updates-yes" class="act" on:click={press(|n| change(n, |_, d| d.asked_updates(true)))}>"Yes"</button>
                                <button id="updates-no" class="act bare need-quiet" on:click={press(|n| change(n, |_, d| d.asked_updates(false)))}>"No"</button>
                            </div>
                        </div>
                    }
                </div>
            }
            {|doc: &mut Document, at| more(doc, at)}
            if gone {
                for it in removed.iter(), key = format!("gone-{}", it.id) {
                    <div>{|doc: &mut Document, at| undo_just(doc, at, it)}</div>
                }
            }
        </div>
    )
}

/// There is something to check: this computer alone, and agents that are not here, are nothing.
pub(super) fn could_check(d: &Desk, page: &Page) -> bool {
    page.connected.rows().iter().any(|row| match *row {
        Row::Agent(at) => agent(d, at).is_some_and(|it| it.version.is_some()),
        Row::This | Row::Way | Row::Offer => false,
        Row::Theirs { .. } | Row::Computer(_) | Row::Phone(_) | Row::Server(_) | Row::GitHub => true,
    })
}

pub(super) fn checks(nova: &mut Nova) {
    devices::look(nova);
    let relay = nova.see::<Devices>().any();
    change(nova, |page, d| page.connected.check(d, relay));
}

pub(super) fn copies(nova: &mut Nova) {
    let text = change(nova, |page, d| page.connected.report(d, env!("CARGO_PKG_VERSION")));
    copy(nova, text);
}

fn copy(nova: &mut Nova, text: String) {
    nova.copy(text);
    nova.tell("Copied, without names or keys");
}

/// What it is, in one picture: the mark of a service or of who makes an agent, or the kind of thing.
fn picture(d: &Desk, row: Row, known: Option<&Service>) -> Mark {
    if let Some(it) = known {
        return Mark::Is(None, connect::mark(it));
    }
    let icon = match row {
        Row::Agent(at) => agent(d, at).map_or(Icon::MessageSquare, |it| marks::agent(&it.name)),
        Row::Theirs { computer, at } => {
            works::their(d, computer, at).map_or(Icon::MessageSquare, |it| marks::agent(&it.name))
        }
        Row::This => marks::computer(d.computer_at(HERE).map(|it| it.made).unwrap_or_default()),
        Row::Computer(at) => {
            let its = d.own_computers().into_iter().find(|it| it.0 == at);
            marks::computer(its.map(|it| it.1.made).unwrap_or_default())
        }
        // A computer that only uses this one says no more of itself.
        Row::Phone(_) if !nova_desk::connected::is_phone(d, row) => marks::computer(Default::default()),
        Row::Way | Row::Phone(_) | Row::Offer => Icon::Phone,
        Row::GitHub => Icon::ServiceGithub,
        Row::Server(id) if d.server(id).is_some_and(|it| it.reach.mailbox().is_some()) => Icon::Inbox,
        Row::Server(_) => Icon::Plug,
    };
    let of = match row {
        Row::Agent(_) | Row::Theirs { .. } | Row::GitHub => None,
        Row::This | Row::Computer(_) | Row::Way | Row::Phone(_) | Row::Offer => Some(Of::Computers),
        Row::Server(_) if icon == Icon::Inbox => Some(Of::Letters),
        Row::Server(_) => Some(Of::Web),
    };
    Mark::Is(of, icon)
}

fn known(d: &Desk, row: Row) -> Option<&'static Service> {
    match row {
        Row::Server(id) => {
            let it = d.server(id)?;
            let gmail = it.reach.mailbox().is_some_and(|address| address.ends_with("@gmail.com"));
            if gmail { services::by_key("gmail") } else { services::known(it) }
        }
        Row::GitHub => services::by_key("github"),
        _ => None,
    }
}

/// GitHub has a row.
pub fn github(d: &Desk) -> bool {
    asked(d, Row::GitHub).is_none_or(|(_, it)| !matches!(it.is, Is::Missing | Is::Unused))
}

/// It is known whether it is here.
pub fn looked_for_github(d: &Desk) -> bool {
    asked(d, Row::GitHub).is_some()
}

/// For which projects it is there. Nothing when it is there for all of them, as everything is at first.
fn reach(d: &Desk, it: &Server) -> String {
    let here = d.host_of(it.id.0);
    let all = d.projects().into_iter().filter(|project| d.host_of(project.id.0) == here);
    let (off, on): (Vec<_>, Vec<_>) = all.partition(|project| it.not_in.contains(&project.id));
    reaches(&on.iter().map(|it| it.name).collect::<Vec<_>>(), &off.iter().map(|it| it.name).collect::<Vec<_>>())
}

/// The same for whatever is on in some projects and off in others.
pub fn reaches(on: &[&str], off: &[&str]) -> String {
    match (on, off) {
        (_, []) => String::new(),
        ([one], _) => only(one),
        (_, [one]) if *one == NO_PROJECT => "Only in projects".into(),
        (_, [one]) => format!("Not in {one}"),
        ([], _) => "In no project".into(),
        _ => format!("{} of {} projects", on.len(), on.len() + off.len()),
    }
}

pub fn only(name: &str) -> String {
    if name == NO_PROJECT { "Only without a project".into() } else { format!("Only in {name}") }
}

/// What of it one reads. The tick says already that it works, and the button that it is not here.
fn seen(about: &str) -> String {
    let works = |says: &&str| about.strip_prefix(*says).is_some_and(|rest| rest.is_empty() || rest.starts_with(", "));
    let rest = match ["signed in", "on this computer", "awake"].into_iter().find(works) {
        Some(says) => about[says.len()..].trim_start_matches(", "),
        None => about.strip_prefix("not on this computer, ").unwrap_or(about),
    };
    begins_large(rest)
}

/// What stands before the words of a row. They begin on one edge, also after nothing.
pub enum Mark {
    /// Nova looks how it stands.
    Waits,
    Nothing,
    Is(Option<Of>, Icon),
}

/// One row of Connections or Skills: picture, words, state and tick, optional action, and a second line when opened.
#[allow(clippy::too_many_arguments)]
pub fn plug_row(
    doc: &mut Document,
    at: NodeId,
    page: &Page,
    row: At,
    class: &str,
    comes: bool,
    mark: Mark,
    gone: Option<&Absent>,
    head: (&str, &str, Option<&str>, &str),
    silent: Option<Ms>,
    end_of: (&[&str], bool, bool),
    also: Option<(&str, Press)>,
    action: Option<(&str, bool, Press)>,
    more: impl Fn(&mut Document, NodeId) -> NodeId,
) -> NodeId {
    let (at_it, open) = (page.at == Some(row), page.open == Some(row));
    let (title, about, note, extra) = head;
    let read = if class == "row-of plug-row" { seen(about) } else { about.into() };
    // The row of that computer has the mark on its own picture, and says since when. Another one has the sign of it.
    let heard = [title, about, extra].into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(", ");
    let (mut all, mut button) = (NodeId::default(), NodeId::default());
    let computer = matches!(row, At::Connected(Row::This | Row::Computer(_) | Row::Way | Row::Phone(_) | Row::Offer));
    // With a time in it, it is said anew each time that this is another one.
    let label = silent.is_none().then_some(&heard);
    let node = ui!(retain doc, at =>
        <div ref={&mut all} id={row::id_of(row)} class={class} class:here={at_it} class:open={open} class:comes={comes} role="group" aria-label={label.cloned()}>
            <div class="plug-line">
                <button ref={&mut button} class="entry plug-entry" aria-expanded={open.to_string()} aria-label={label.cloned()}
                    on:click={press(move |n| {
                        change(n, |page, _| page.toggle(row));
                        // Whoever looks at a computer that is away wants it there.
                        if matches!(row, At::Connected(Row::Computer(_))) { n.retry_connections(); }
                        // What one can do with it stands at its end.
                        n.later(move |doc, _| if let Some(it) = doc.get_element_by_id(&row::id_of(row)) { crate::unroll::keeps(doc, it) });
                    })}>
                    if let Some(it) = gone.filter(|_| computer) { <i class="plug-mark plug-computer">{|doc: &mut Document, at| theirs(doc, at, |doc, at| signs::asleep(doc, at, it.made, it.silent))}</i> }
                    else if let Mark::Is(of, icon) = mark { <i class="plug-mark" class:plug-computer={computer}>{|doc: &mut Document, at| sign_of(doc, at, of, icon)}</i> }
                    else { <span>if let Mark::Waits = mark { {|doc: &mut Document, at| signs::waits(doc, at)} }</span> }
                    <span class="plug-what">
                        <b class:fades={!open}>{title}</b>
                        if let Some(then) = silent { <span class:fades={!open}>{|doc: &mut Document, at| clock::tells(doc, at, then, |ms| seen(&words::silent(ms)))}</span> }
                        else if let Some(it) = gone.filter(|_| !computer) { <span>{|doc: &mut Document, at| signs::gone(doc, at, it, true)}</span> }
                        else if !read.is_empty() { <span class:fades={!open}>{&read}</span> }
                        if let Some(note) = note { <span class="skill-note">{note}</span> }
                    </span>
                </button>
                // The ticks stand under each other at the end.
                if let Some((words, does)) = &also { <button id={format!("also-{}", row::id_of(row))} class="act bare" data-does="also" on:click={Press::clone(does)}>{*words}</button> }
                if let Some((words, false, does)) = &action { <button id={format!("does-{}", row::id_of(row))} class="act bare" data-does="does" on:click={Press::clone(does)}>{*words}</button> }
                {|doc: &mut Document, at| end(doc, at, end_of.0, end_of.1, end_of.2)}
                if let Some((words, true, does)) = &action { <button id={format!("does-{}", row::id_of(row))} class="act main" data-does="does" on:click={Press::clone(does)}>{*words}</button> }
            </div>
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, open, |doc, at| ui!(retain doc, at => <div class="entry-more plug-more">{|doc: &mut Document, at| more(doc, at)}</div>))}
        </div>
    );
    if let Some(then) = silent {
        for it in [all, button] {
            let (title, extra) = (title.to_owned(), extra.to_owned());
            clock::names(doc, it, "aria-label", then, move |ms| listed(&[&title, &words::silent(ms), &extra]));
        }
    }
    node
}

pub(super) fn one(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, row: Row, only: bool) -> NodeId {
    let d = &nova.desk;
    let it = page.connected.stands(d, row);
    let known = known(d, row);
    let place_of = page.connected.place(d, row);
    // What this computer says of its own part is not true of the other one's.
    let ours = places::is_here(d, place_of);
    let server = if let Row::Server(id) = row { d.server(id) } else { None };
    let (new, just) = match (server, row) {
        (Some(it), _) => (page.plugs.is_new(it.id), page.plugs.is_just(it.id)),
        (_, Row::Agent(at)) => (false, agent(d, at).is_some_and(|it| page.plugs.is_signed(&it.name))),
        _ => (false, false),
    };
    let mailbox = server.is_some_and(|it| it.reach.mailbox().is_some());
    let good = !it.bad && !it.idle;
    let title = known.filter(|_| !mailbox).map_or_else(|| it.title.clone(), |it| it.name.into());
    // GitHub is no server, and says there only that it is signed in.
    let about =
        known.filter(|_| good && ours && server.is_none()).map_or_else(|| it.about.clone(), |it| it.what.into());
    // The head over it says so already, and its button. Its label still does.
    let said = works::several(d) && place_of.at == works::Where::SignIn && about.eq_ignore_ascii_case("not signed in");
    let about = if said { String::new() } else { about };
    let waits = asking(d, row)
        || matches!(row, Row::Agent(at) if agent(d, at).is_some_and(|it| it.renewing || page.connected.signs.contains_key(&it.name)))
        || row == Row::GitHub && it.idle && page.connected.gets == Gets::Runs
        || server.is_some_and(|it| {
            it.on
                && (it.login == Some(Login::Waiting)
                    || it.works == Works::Trying
                        && (it.tools.is_empty()
                            || it.loading
                            || it.trying.is_some_and(|(began, _)| d.now() - began >= 10_000)))
        });
    let elsewhere = server.and_then(|it| d.host_of(it.id.0)).filter(|h| Some(*h) != here(d));
    // It is here too by now, and only its place waits for the pointer.
    let elsewhere = elsewhere.filter(|_| here(d).is_none() || place_of.at != works::Where::Here);
    // At its end only what is unusual is said. Whatever works has its tick.
    let gone = match row {
        Row::Computer(at) => d.absent(at),
        // Signed out there is another thing, and one can do something about it.
        _ => it.away.or(elsewhere).and_then(|h| d.absent(h)).filter(|who| about == who.says()),
    };
    let state = match (server, row) {
        (Some(it), _) if good && ours && !just && !mailbox => reach(d, it),
        // Of one alone that is no news.
        (_, Row::Agent(at))
            if good
                && ours
                && !just
                && begins(d, at)
                && agents(d).iter().filter(|it| it.version.is_some()).count() > 1 =>
        {
            "Default agent".into()
        }
        _ => String::new(),
    };
    let writes = if server.is_some_and(|it| it.writes) && good && !just { "Agents may change things" } else { "" };
    let differs = if let (Row::Agent(which), Some(home)) = (row, here(d)) {
        agent(d, which).map_or("", |it| may_one::differs(d, home, &it.name))
    } else {
        ""
    };
    let place = elsewhere
        .and_then(|h| d.computer_of(h))
        .filter(|it| ours && gone.is_none() && !about.contains(*it))
        .unwrap_or("");
    let extra = if asking(d, row) {
        "being checked"
    } else if said {
        "not signed in, needs you"
    } else if it.bad {
        "needs you"
    } else {
        ""
    };
    let action = it.does.as_ref().map(|(words, does)| {
        let does = does.clone();
        (&**words, it.bad && only, press(move |n| act(n, row, &does)))
    });
    let also = it.also.as_ref().map(|(words, does)| {
        let does = does.clone();
        (*words, press(move |n| act(n, row, &does)))
    });
    // When it is the same as the name, that stands there already.
    let short = |nick: &str| if nick == title { "Short name".into() } else { format!("Short name: {nick}") };
    let called = computer(d, row).map(|at| (at, short(&d.nick(at))));
    let action = action.or_else(|| {
        called.as_ref().map(|(at, words)| {
            let at = *at;
            (
                &**words,
                false,
                press(move |n| {
                    change(n, |page, _| page.open = Some(At::Connected(row)));
                    super::write(n, Field::Nick(at));
                }),
            )
        })
    });
    // Whose sign-in it is can be changed where one sees that there is one.
    let action = action.or_else(|| {
        let (Row::Agent(which), Some(on)) = (row, here(d)) else { return None };
        let agent = agent(d, which).filter(|_| good && ours)?;
        if programs::takes_others(&agent.name) {
            return Some(("Add a plan", false, press(move |n| offers(n, which, row))));
        }
        let agent = agent.accounts.as_ref().map(|_| agent.name.clone())?;
        let under = format!("does-{}", id_of(row));
        Some((
            accounts::SWITCH,
            false,
            press(move |n| {
                accounts::open(n, on, agent.clone(), Under::Row { pressed: under.clone(), wide: accounts::WIDE }, None)
            }),
        ))
    });
    plug_row(
        doc,
        at,
        page,
        At::Connected(row),
        "row-of plug-row",
        new,
        if waits { Mark::Waits } else { picture(d, row, known) },
        gone.as_ref(),
        (&title, &about, None, extra),
        it.silent,
        (&[writes, differs, &state, place], good && !waits, just),
        also,
        action,
        |doc, at| more(doc, at, nova, page, row, &it),
    )
}

/// The end of a row: what is unusual about it, and the tick of what works. New: it says so in green.
pub fn end(doc: &mut Document, at: NodeId, says: &[&str], good: bool, just: bool) -> NodeId {
    let says = says.iter().filter(|it| !it.is_empty()).map(|it| (*it).to_owned()).collect::<Vec<_>>();
    ui!(retain doc, at =>
        <span class="plug-end" class:good={just}>
            for word in says.iter(), key = word.clone() { <span class="plug-state fades">{word}</span> }
            if just { <span>"Connected"</span> }
            if good { <i:check/> }
        </span>
    )
}

/// The second line: what was seen, when, and what else one can do.
fn more(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, row: Row, it: &Stands) -> NodeId {
    let d = &nova.desk;
    let said = looked(d, row);
    let server = if let Row::Server(id) = row { d.server(id) } else { None };
    let road = match row {
        Row::Phone(_) => id_of(row).strip_prefix("phone-").map(str::to_owned),
        Row::Computer(at) => {
            d.own_computers().iter().find(|(h, _)| *h == at).and_then(|(_, it)| it.road).map(str::to_owned)
        }
        _ => None,
    };
    ui!(retain doc, at =>
        <div class="centre-says">
            if let Some(at) = computer(d, row).filter(|at| page.field == Some(Field::Nick(*at))) {
                <div>{|doc: &mut Document, node| super::row::field(Field::Nick(at), "Up to 10 letters. None: as it comes", &d.nick(at))(doc, node)}</div>
            }
            // A check may finish during a press. Its report grows below the buttons.
            if let Row::Agent(which) = row { <div>{|doc: &mut Document, at| { let (first, rest) = of_agent(d, which, &page.connected.alone(d, row)); ways_more(doc, at, format!("more-{}", id_of(row)), &first, &rest) }}</div> }
            if let Some(road) = &road { <div>{|doc: &mut Document, at| devices::removes(doc, at, nova, road)}</div> }
            if let Some((words, when)) = &said {
                // Of what works the row has said it.
                if !words.is_empty() && (it.bad || it.idle) { <p>{words}</p> }
                <p class="connected-when">{when}</p>
            }
            if let Some(server) = server { <div>{|doc: &mut Document, at| of_server(doc, at, &nova.desk, server, it, said.is_none(), page.tools == Some(server.id))}</div> }
            {|doc: &mut Document, at| places::others(doc, at, nova, page, row)}
        </div>
    )
}

/// The place of the computer that this row is about.
fn computer(d: &Desk, row: Row) -> Option<usize> {
    match row {
        Row::This => here(d),
        Row::Computer(at) => Some(at),
        _ => None,
    }
}

fn agents(d: &Desk) -> &[AgentInfo] {
    here(d).and_then(|at| d.agents_at(at)).unwrap_or_default()
}

/// New sessions begin with this one.
fn begins(d: &Desk, at: usize) -> bool {
    agent(d, at).is_some_and(|it| here(d).and_then(|h| d.begins_with(h)) == Some(&*it.name))
}

/// What else one can do about an agent: what one comes for, and the rest.
fn of_agent(d: &Desk, at: usize, stands: &Stands) -> (Vec<Way>, Vec<(Icon, Way)>) {
    let Some(it) = agent(d, at) else { return (vec![], vec![]) };
    // After Add the row can already say signed in while the list still lacks the version.
    let there = it.version.is_some() || (!stands.idle && !stands.bad);
    let (mut first, mut ways) = (vec![], vec![]);
    if there && !stands.bad && !begins(d, at) {
        let name = it.name.clone();
        first.push(way("usual", "Use it for new sessions", move |n| {
            change(n, |_, d| {
                if let Some(h) = here(d) {
                    d.begin_with(h, &name)
                }
            })
        }));
    }
    if let Some(out) = programs::signs_out(it).filter(|_| nova_desk::connected::signed_in(d, at)) {
        // Its program keeps one sign-in: another one takes its place, and what works with it is asked first.
        if let Some(home) = here(d).filter(|_| it.accounts.is_none()) {
            let (name, own) = (it.name.clone(), it.name.clone());
            let changes = move |n: &mut Nova| first::change::asks(n, home, &name, None);
            ways.push((Icon::Users, way("change-account", accounts::CHANGE, changes)));
            let leaves = move |n: &mut Nova| first::change::signs_out(n, home, &own, &out);
            ways.push((Icon::X, way("sign-out", "Sign out", leaves)));
        } else {
            ways.push((Icon::X, way("sign-out", "Sign out", move |n| first::go(n, &out))));
        }
    }
    // Of the plans of others it is signed out of one at a time.
    for (id, name) in programs::used(it).into_iter().filter(|(id, _)| programs::has_signed_in(it, id)) {
        if let Some((one, out)) = programs::USES.iter().find(|it| it.id == id).zip(programs::signs_out_of(it, id)) {
            let own = it.name.clone();
            let leaves = move |n: &mut Nova| {
                if let Some(home) = here(&n.desk) {
                    first::change::signs_out_of(n, home, &own, one.id, &out);
                }
            };
            ways.push((Icon::X, way(one.id, format!("Sign out of {name}"), leaves)));
        }
    }
    if !matches!(stands.does, Some((_, Does::Program(_) | Does::Back(_)))) {
        ways.push((
            Icon::Folder,
            way("program", if there { "Another program" } else { "Choose the program" }, move |n| choose(n, at)),
        ));
    }
    for (key, other) in ["use-0", "use-1", "use-2"].into_iter().zip(it.others.iter().cloned()) {
        ways.push((Icon::Folder, way(key, format!("Use {other}"), move |n| uses(n, at, Some(&other)))));
    }
    // Its own word looks whether there is one, where Nova knows of none.
    if let Some(looks) = programs::updates(it).filter(|_| there && it.newer.is_empty() && !it.renewing) {
        ways.push((Icon::RefreshCw, way("update", LOOKS, move |n| first::go(n, &looks))));
    }
    ways.extend(
        here(d).filter(|_| there).and_then(|home| may_one::one(d, home, it, format!("more-{}", id_of(Row::Agent(at))))),
    );
    if there {
        ways.push((Icon::Trash, way("remove", "Remove", move |n| uses(n, at, Some("")))));
    }
    (first, ways)
}

/// What Nova does there, each with what stands before it.
const MAYS: [(May, &str, &str); 3] = [
    (May::Reads, "reads", "Reads"),
    (May::Presses, "presses", "Does what I press"),
    (May::Agents, "agents-may", "Agents may too"),
];

pub(super) fn of_server(
    doc: &mut Document,
    at: NodeId,
    d: &Desk,
    it: &Server,
    stands: &Stands,
    unasked: bool,
    named: bool,
) -> NodeId {
    let (id, name, mailbox) = (it.id, &it.name, it.reach.mailbox());
    let why = if let (Works::No(why), true) = (&it.works, unasked) {
        Some(why).filter(|w| stands.about != **w)
    } else {
        None
    };
    let what = if mailbox.is_some() { "Its password is".into() } else { it.keys.join(", ") };
    // The words of a program. They stand behind a press, and only where nothing else says what it can do.
    let tools = mailbox.is_none() && services::known(it).is_none() && !it.tools.is_empty();
    let named = tools && named;
    let names = it.tools.iter().filter(|_| named).map(|tool| &*tool.name).collect::<Vec<_>>().join(", ");

    // What one switches: its words, its name for the code and for who hears it, and a line under it.
    let does =
        |does: DoServer| Rc::new(move |n: &mut Nova| n.act(|d| d.do_server(does.clone()))) as Rc<dyn Fn(&mut Nova)>;
    // The first yes to what goes to a model is asked with all of it.
    let lets = |goes: &'static Goes, on: bool, does: DoServer| {
        Rc::new(move |n: &mut Nova| {
            let does = does.clone();
            goes::lets(n, goes, on, move |n| n.act(|d| d.do_server(does)));
        }) as Rc<dyn Fn(&mut Nova)>
    };
    let mut all = vec![(
        "In use".to_owned(),
        format!("switch-{id}"),
        name.clone(),
        it.on,
        does(DoServer::Switch { id, on: !it.on }),
        None,
    )];
    if let Some(on) = it.mail {
        let (heard, brings) =
            (format!("What is new in {name}, in the Inbox"), nova_desk::brings::says(it).filter(|_| on));
        all.push((
            "What is new there, in the Inbox".into(),
            format!("mail-{id}"),
            heard,
            on,
            does(DoServer::Mail { id, on: !on }),
            brings,
        ));
    }
    if it.reach.is_own() {
        let on = it.agents;
        let heard = format!("Agents may read {}", mailbox.unwrap_or(name));
        let (whose, about) = if mailbox.is_some() {
            (&READS_MAIL, LETTERS)
        } else {
            (&READS, goes::from(nova_model::brain::Kind::Message))
        };
        all.push((
            "Agents may read it".into(),
            format!("agents-{id}"),
            heard,
            on,
            lets(whose, !on, DoServer::Agents { id, on: !on }),
            Some(if on && !it.inbox { NOT_THERE } else { about }.to_owned()),
        ));
    }
    // What comes in at these is no letter, also before the first look there.
    if it.is_post() && services::known(it).is_none_or(|one| !SERVICES.contains(&one.key)) {
        let on = it.thinks;
        let (words, whose) = goes::thinks(it);
        all.push((
            words.into(),
            format!("thinks-{id}"),
            format!("{words}, {name}"),
            on,
            lets(whose, !on, DoServer::Thinks { id, on: !on }),
            Some(LETTERS.to_owned()),
        ));
    }
    // All that a yes there means, for who points at it.
    let whole = |key: &str| match key.split('-').next() {
        Some("agents") => format!("{MAY_READ}. {}", READS_MAIL.whole),
        Some("thinks") => goes::thinks(it).1.whole.to_owned(),
        _ => String::new(),
    };
    // Only what comes into the Inbox has something there to press.
    let mays: Vec<_> =
        MAYS.into_iter().filter(|(may, ..)| mailbox.is_none() && (*may != May::Presses || it.mail.is_some())).collect();
    // Each project where somebody works now, and those where it is off.
    let there = it.on && it.is_open();
    for to in d.projects().into_iter().filter(|to| there && d.host_of(to.id.0) == d.host_of(id.0)) {
        let (workspace, on) = (to.id, !it.not_in.contains(&to.id));
        let turns = does(DoServer::SwitchIn { id, workspace, on: !on });
        all.push((
            nova_desk::words::in_project(to.name),
            format!("in-{workspace}"),
            format!("{name} in {}", to.name),
            on,
            turns,
            None,
        ));
    }
    // What one comes for, and behind three dots the rest.
    let (mut first, mut rest) = (vec![], vec![]);
    if it.login.is_none_or(|it| it == Login::Saved)
        && !matches!(stands.does, Some((_, Does::Look)))
        && it.works != Works::Trying
        && !nova_desk::brings::changed(it)
    {
        first.push(way("try", "Try it again", move |n| change(n, |_, d| ask(d, Row::Server(id)))));
    }
    if it.login == Some(Login::Saved) {
        rest.push((Icon::X, ("sign-out", "Sign out".into(), does(DoServer::SignOut { id }))));
    }
    if let Some(address) = mailbox.map(str::to_owned) {
        rest.push((Icon::Pencil, way("password", "Another password", move |n| again(n, &address))));
    }
    if tools {
        first.push(way("tools", "What it can do", move |n| change(n, |page, _| page.tools = (!named).then_some(id))));
    }
    if !it.brings.is_empty() {
        let text = nova_desk::brings::report(it);
        rest.push((Icon::Copy, way("copy", "Copy what was found", move |n| copy(n, text.clone()))));
    }
    // What came with a plugin goes with it.
    if plugin_of(d, Row::Server(id)).is_none() {
        rest.push((Icon::Trash, way("remove", "Remove", move |n| change(n, |page, d| page.remove_server(d, id)))));
    }
    ui!(retain doc, at =>
        <div class="centre-says">
            if let Some(why) = why { <p>{why}</p> }
            if !it.keys.is_empty() { <p class="connected-when">{format!("{what} in the key store of the computer")}</p> }
            if !mays.is_empty() {
                <div class="connected-line"><span>{format!("In {}, Nova", services::known(it).map_or(&**name, |it| it.name))}</span>
                    {|doc: &mut Document, at| several(doc, at, &format!("What Nova does in {name}"), "several",
                        mays.iter().map(|(may, key, words)| (format!("{key}-{id}"), (*words).into(), *may)), it.may(), move |n, may| connect::may(n, id, may))}
                </div>
            }
            for (words, key, heard, on, does, under) in all.iter(), key = key.clone() {
                <div class="centre-says" title={whole(key)}>
                    {|doc: &mut Document, at| { let does = Rc::clone(does); switch_line(doc, at, "connected-line", (words, None), (key, heard), *on, move |n| does(n)) }}
                    if let Some(under) = under { <p class="connected-when">{under}</p> }
                </div>
            }
            if named { <p>{&names}</p> }
            <div>{|doc: &mut Document, at| ways_more(doc, at, format!("more-{}", id_of(Row::Server(id))), &first, &rest)}</div>
        </div>
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words said "Another computer" and the sign beside them was a phone.
    #[test]
    fn a_computer_that_only_uses_this_one_has_the_sign_of_a_computer() {
        let mut desk = Desk::open([], 0, [0; 16]);
        desk.link(HERE);
        let host = nova_model::Host {
            id: nova_model::HostId::new(),
            name: "Studio".into(),
            system: "macos".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        };
        let start = nova_model::StartId::new();
        desk.hear(
            HERE,
            nova_model::Down::Welcome { protocol: nova_model::PROTOCOL, host, start, nova: nova_model::ThingId::new() },
        );
        let device = |at: u8, name: &str| nova_model::health::Device {
            id: format!("{at:02x}").repeat(32),
            name: name.into(),
            here: false,
            heard: 0,
        };
        desk.hear(HERE, nova_model::Down::Devices(vec![device(1, "iPhone"), device(2, "window")]));
        let sign = |at: u8| match picture(&desk, Row::Phone([at; 32]), None) {
            Mark::Is(_, sign) => Some(sign),
            Mark::Waits | Mark::Nothing => None,
        };
        assert_eq!((sign(1), sign(2)), (Some(Icon::Phone), Some(marks::computer(Default::default()))));
    }
}
