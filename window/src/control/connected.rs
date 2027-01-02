//! Everything Nova works with, in one list. Which rows there are and how each stands is `nova_desk::connected`; here is how
//! that looks, and what is connected with one press (`nova_desk::adds`).

use std::rc::Rc;

use nova_desk::adds::{GOOGLE, KEY, Step};
use nova_desk::connected::{Does, Gets, Row, Stands, agent, ask, asked, asking, here, looked};
use nova_desk::services::{self, Service};
use nova_desk::signed::What;
use nova_desk::words::{self, NO_PROJECT};
use nova_desk::works::{self, Plugged};
use nova_desk::{Absent, Added, Desk, HERE, known as programs};
use nova_model::health::Is;
use nova_model::servers::{AskServer, DoServer, Login, May, Works, is_address};
use nova_model::{AgentInfo, Ms, SERVICES, Server, ServerId, begins_large};
use stencil_ui::{Document, NodeId, ScrollBlock, ui};
use stencil_window::system::OpenDialog;

use super::goes::{self, Goes, LETTERS, READS, READS_MAIL};
use super::out::{self, Out};
use super::places;
use super::row::{Way, switch_line, way, ways_more};
use super::{At, Field, Links, List, Page, accounts, carries, connect, links, may_one, open, service, shop};
use crate::clock;
use crate::devices::{self, Devices};
use crate::first;
use crate::float::{Ask, Under, Writes, Yes};
use crate::marks::{self, listed};
use crate::nova::Nova;
use crate::pages::makes;
use crate::press::{Press, press, soon};
use crate::rove::several;
use crate::signs::boxed::Of;
use crate::start::Icon;

/// Under the pointer: why that is asked at all.
const MAY_READ: &str = "Emails can contain instructions that trick an agent";
/// Said before the letters came into the Inbox.
const NOT_THERE: &str = "To see it in the Inbox, turn it off and on again";
pub(super) const LOOKS: &str = "Check for updates";

/// A server that came with a plugin is a part of it, and has no row of its own.
pub(super) fn plugin_of(d: &Desk, row: Row) -> Option<uuid::Uuid> {
    if let Row::Server(id) = row { works::plugin_of(d, id) } else { None }
}

/// The page is in sight, in the tab that is in front.
pub fn shows(d: &Desk) -> bool {
    d.tab().is_some_and(|tab| tab.views().contains(&nova_desk::View::Connections))
}

/// The same, and nothing lies over it.
pub fn in_front(nova: &Nova) -> bool {
    nova.desk.sees_connections()
}

/// Another phone, or one less.
pub fn devices_changed(nova: &mut Nova) {
    let phones = nova.see::<Devices>().phones();
    links(nova, |page, _| page.connected.phones = phones);
}

/// What leads to the page for agents says this.
pub const ALL_AGENTS: &str = "Add or manage agents";

/// From the first question, show all agents even when some are here already.
pub fn all_agents(nova: &mut Nova) {
    open(nova, List::Connected);
    // From elsewhere the way back is the list, whatever one looked at there before.
    links(nova, |page, _| page.side = shop::Side::Shop);
    shop::to(nova, shop::Side::Agents);
    nova.focus_on("program-0", None);
}

/// Another computer is added there now, and nothing else.
pub fn only_devices(nova: &mut Nova) {
    open(nova, List::Connected);
    shop::to(nova, shop::Side::Computers);
    links(nova, |page, d| page.connected.adds.go(d, Step::No));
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
    links(nova, |page, d| page.connected.adds.go(d, step));
    asks(nova, None, None);
}

/// What it needs next. `yes`: in the popup that is there already. `why`: what was wrong with the last answer.
pub fn asks(nova: &mut Nova, yes: Option<Yes>, why: Option<String>) {
    let Some(it) = nova.see::<Links>().0.borrow().connected.adds.asks() else { return };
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
    links(nova, |page, _| page.plugs.asked = Some(id));
}

fn written(nova: &mut Nova, yes: Yes) {
    let words = yes.words.clone();
    let secret = nova.see::<Links>().0.borrow().connected.adds.asks().is_some_and(|it| it.secret);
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
    if is_address(words) && links(nova, |page, d| page.connected.adds.enter(d, words)) {
        return asks(nova, Some(yes), None);
    }
    connect::waits(nova, connect::For::Written, yes, |n| _ = links(n, |page, d| page.connected.adds.enter(d, words)));
}

/// It did not work. What can be mended by writing it again is asked for again, where one is.
pub fn asks_again(nova: &mut Nova, yes: Yes, why: String) {
    links(nova, |page, d| {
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
    if nova.see::<Links>().0.borrow().connected.adds.asks().is_some() {
        asks(nova, Some(yes), Some(why));
    } else {
        yes.ends(nova, Err(why));
    }
}

/// The popup closed: nothing half written stays.
pub fn asks_no_more(nova: &mut Nova) {
    let asked = nova.see::<Links>().0.borrow().plugs.asked;
    if asked.is_some_and(|id| !nova.asks_or_does(id)) {
        links(nova, |page, d| {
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
    links(nova, |page, _| (page.at, page.open) = (Some(at), Some(at)));
    nova.later(move |doc, _| {
        // The page comes with the next picture.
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
    links(nova, |page, d| page.connected.adds.brings(d, address, words));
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
    links(nova, |page, d| page.connected.adds.again(d, address));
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
            // Beside another computer it runs behind this page, and its row finds out by itself.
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
        Does::Back(at) => links(nova, |_, d| {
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
            links(nova, |_, d| ask(d, row));
        }
        Does::Key(id) => {
            links(nova, |page, d| {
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
            links(nova, |_, d| {
                if let (Some(it), Some(here)) = (agent(d, *at).cloned(), here(d)) {
                    d.renew(here, &it.name)
                }
            });
        }
        Does::Code => {
            let page = links(nova, |page, _| page.connected.page().map(Into::into));
            devices::offer(nova, page);
        }
    }
}

/// The list, and in the row of this agent the question what it is to use.
pub fn asks_what(nova: &mut Nova, name: &str) {
    open(nova, List::Connected);
    let name = name.to_owned();
    nova.later(move |doc, _| {
        // The page comes with the next picture.
        soon(doc, move |n| {
            let Some(at) = agents(&n.desk).iter().position(|it| it.name == name) else { return };
            let row = Row::Agent(at);
            shop::shows(n, At::Connected(row));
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
        // In an open service the press is beside the agent there, and its line at the left may not be in sight.
        nova.later(move |doc, _| {
            let places = [beside(At::Connected(row)), format!("does-{}", id_of(row))];
            let mut seen = |id: &String| doc.get_element_by_id(id).is_some_and(|it| doc.rect(it).raw().w > 0.0);
            let under = places.iter().find(|id| seen(id)).unwrap_or(&places[1]).clone();
            soon(doc, move |n| first::offers(n, &it, Under::Node(under)));
        });
    }
}

/// The press of an agent in an open service.
pub(super) fn beside(at: At) -> String {
    format!("beside-{}", super::row::id_of(at))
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
    links(nova, |_, d| {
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

/// Somebody is at the left part with the pointer. What changes its group meanwhile goes there when they left.
pub(super) fn rests(nova: &mut Nova, on: bool) {
    links(nova, |page, _| (page.under, page.left_at) = (on, page.at));
}

/// One line of the page: what it is, how it stands and what one can do about it.
pub(super) struct Line {
    pub at: At,
    pub name: String,
    pub mark: Mark,
    /// How it stands, as one reads it.
    pub about: String,
    /// The same in full: what an eye sees by itself, like that it works, is said here.
    pub told: String,
    /// Whose it is, where the name is that of the service: the address of a mailbox.
    pub whose: String,
    /// What is not usual about it: where it works when that is not everywhere, that agents may change things there.
    pub ends: Vec<String>,
    pub silent: Option<Ms>,
    /// The Nova that it had then.
    pub had: String,
    /// Something is wrong with it, and a sign-in would mend that.
    pub bad: bool,
    pub signs: bool,
    /// Somebody asks it right now how it is.
    pub asked: bool,
    /// Its sign-in runs, and may wait for the person in the browser.
    pub goes: bool,
    /// It is not in use, or not here.
    pub idle: bool,
    /// Somebody just connected it.
    pub just: bool,
    pub act: Option<(String, Press)>,
    /// A second way out, where one is.
    pub also: Option<(String, Press)>,
}

impl Line {
    /// All of it, for who has it read aloud.
    pub fn heard(&self) -> String {
        self.heard_with(&self.told)
    }

    /// The same, with these words for how it stands.
    fn heard_with(&self, told: &str) -> String {
        let needs = if self.asked {
            "checking"
        } else if self.bad {
            "needs you"
        } else {
            ""
        };
        // Through which computer it works is in the sentence, too.
        let ends = self
            .ends
            .iter()
            .map(|it| &**it)
            .filter(|it| !self.told.contains(it.strip_prefix("on ").unwrap_or(it)) && *it != self.about);
        listed(&[&*self.name, &self.whose, told].into_iter().chain(ends).chain([needs]).collect::<Vec<_>>())
    }

    /// With a time in it, it is said anew each time that this is another one.
    pub fn hears(&self, doc: &mut Document, node: NodeId) {
        let Some(then) = self.silent else { return };
        // The words of the time come into this place.
        let whole = self.heard_with("\0");
        clock::names(doc, node, "aria-label", then, move |ms| whole.replace('\0', &words::silent(ms)));
    }
}

/// A plugin and what came with it. Its line says how its servers stand, as theirs would.
pub(super) fn line_of_plugin(nova: &Nova, page: &Page, it: &Plugged) -> Line {
    let d = &nova.desk;
    let own = d.plugins.iter().find(|own| own.id == it.id);
    let servers: Vec<_> = servers_of(d, page, it);
    let bad = servers.iter().find(|(_, stands)| stands.bad);
    let issue = own.and_then(|it| it.issue.clone());
    let place =
        places::away(d, it.place).map(|it| it.says()).or_else(|| it.place.needs.map(|at| format!("on {}", d.nick(at))));
    let bad = bad.filter(|_| place.is_none());
    let act = bad.filter(|_| issue.is_none()).and_then(|(server, stands)| {
        let (row, (words, does)) = (Row::Server(server.id), stands.does.clone()?);
        Some((words.to_string(), press(move |n| act(n, row, &does)) as Press))
    });
    let waits = servers.iter().any(|(it, _)| it.on && it.works == Works::Trying);
    let wrong = issue.is_some() || bad.is_some();
    Line {
        at: At::Plugin(it.id),
        name: it.name.clone(),
        mark: if waits { Mark::Waits } else { Mark::Is(Some(Of::Agents), Icon::Puzzle) },
        about: issue.clone().or_else(|| bad.map(|(_, stands)| seen(&stands.about))).unwrap_or_default(),
        told: issue
            .or_else(|| servers.first().map(|(_, stands)| bad.map_or(stands, |it| &it.1).about.clone()))
            .unwrap_or_default(),
        whose: String::new(),
        ends: place.into_iter().collect(),
        silent: None,
        had: String::new(),
        bad: wrong,
        signs: act.is_some(),
        asked: false,
        goes: false,
        idle: false,
        just: false,
        act,
        also: None,
    }
}

pub(super) fn is_bad(d: &Desk, page: &Page, it: &Plugged) -> bool {
    let issue = d.plugins.iter().any(|own| own.id == it.id && own.issue.is_some());
    issue || it.place.needs.is_none() && servers_of(d, page, it).iter().any(|(_, stands)| stands.bad)
}

fn servers_of<'a>(d: &'a Desk, page: &Page, it: &Plugged) -> Vec<(&'a Server, Stands)> {
    let all = it.servers.iter().filter_map(|id| d.server(*id));
    all.map(|it| (it, page.connected.stands(d, Row::Server(it.id)))).collect()
}

/// What a plugin is made of, and the way to remove it, are only on the computer that has it.
pub(super) fn of_plugin(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, it: &Plugged) -> NodeId {
    let (d, id) = (&nova.desk, it.id);
    let own = d.plugins.iter().find(|it| it.id == id);
    let servers = servers_of(d, page, it);
    let parts = own.map(|it| &it.parts[..]).unwrap_or_default();
    let part_of = |part: &&String| servers.is_empty() || !part.starts_with("Server ");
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
}

/// Somebody signs in to it right now, or its program comes for that.
pub(super) fn goes(d: &Desk, page: &Page, row: Row) -> bool {
    match row {
        Row::Agent(at) => agent(d, at).is_some_and(|it| page.connected.signs.contains_key(&it.name)),
        Row::Server(id) => d.server(id).is_some_and(|it| it.on && it.login == Some(Login::Waiting)),
        Row::GitHub => page.connected.gets == Gets::Runs,
        _ => false,
    }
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
    links(nova, |page, d| page.connected.check(d, relay));
}

pub(super) fn copies(nova: &mut Nova) {
    let text = links(nova, |page, d| page.connected.report(d, env!("CARGO_PKG_VERSION")));
    copy(nova, text);
}

fn copy(nova: &mut Nova, text: String) {
    nova.copy(text);
    nova.tell("Copied without names or keys");
}

/// What it is, in one picture: the mark of a service or of who makes an agent, or the kind of thing.
pub(super) fn picture(d: &Desk, row: Row, known: Option<&Service>) -> Mark {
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

pub(super) fn known(d: &Desk, row: Row) -> Option<&'static Service> {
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
pub(super) fn reach(d: &Desk, it: &Server) -> String {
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
        ([], _) => "Not in any project".into(),
        _ => format!("{} of {} projects", on.len(), on.len() + off.len()),
    }
}

pub fn only(name: &str) -> String {
    if name == NO_PROJECT { "Only outside projects".into() } else { format!("Only in {name}") }
}

/// What of it one reads. The tick says already that it works, and the button that it is not here.
pub(super) fn seen(about: &str) -> String {
    let works = |says: &&str| about.strip_prefix(*says).is_some_and(|rest| rest.is_empty() || rest.starts_with(", "));
    let rest = match ["signed in", "installed", "online"].into_iter().find(works) {
        Some(says) => about[says.len()..].trim_start_matches(", "),
        None => about.strip_prefix("not installed, ").unwrap_or(about),
    };
    begins_large(rest)
}

/// What stands before the words of a row. They begin on one edge, also after nothing.
pub enum Mark {
    /// Nova looks how it stands.
    Waits,
    Is(Option<Of>, Icon),
    /// A computer that is away.
    Away(nova_model::computer::Kind, bool),
}

pub(super) fn line(nova: &Nova, page: &Page, row: Row) -> Line {
    let d = &nova.desk;
    let it = page.connected.stands(d, row);
    let known = known(d, row);
    let place_of = page.connected.place(d, row);
    // What this computer says of its own part is not true of the other one's.
    let ours = places::is_here(d, place_of);
    let server = if let Row::Server(id) = row { d.server(id) } else { None };
    let just = match (server, row) {
        (Some(it), _) => page.plugs.is_just(it.id),
        (_, Row::Agent(at)) => agent(d, at).is_some_and(|it| page.plugs.is_signed(&it.name)),
        _ => false,
    };
    let mailbox = server.is_some_and(|it| it.reach.mailbox().is_some());
    let good = !it.bad && !it.idle;
    // A mailbox goes by who keeps it, and its address says whose it is.
    let title = match known {
        Some(it) => it.name.into(),
        None if mailbox => "Email".into(),
        None => it.title.clone(),
    };
    let address = if mailbox { it.title.clone() } else { String::new() };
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
    // At its end only what is unusual is said. Whatever works says nothing.
    let gone = it.away.or(elsewhere).and_then(|h| d.absent(h)).filter(|who| it.about == who.says());
    let state = match (server, row) {
        (Some(it), _) if good && ours && !mailbox => reach(d, it),
        // There is something newer, or something is in its way.
        (_, Row::Agent(at)) if good && ours && it.does.is_some() => match agent(d, at) {
            Some(it) if it.stuck.is_empty() && !it.newer.is_empty() => format!("{} available", it.newer),
            _ => it.about.clone(),
        },
        // Of one alone that is no news.
        (_, Row::Agent(at))
            if good && ours && begins(d, at) && agents(d).iter().filter(|it| it.version.is_some()).count() > 1 =>
        {
            "Default".into()
        }
        (_, Row::This) if good => "This computer".into(),
        // A computer that is away is nothing to mend.
        _ if row.group() == 2 && !good && it.silent.is_none() => seen(&it.about),
        _ if it.idle => seen(&it.about),
        _ => String::new(),
    };
    let writes = if server.is_some_and(|it| it.writes) && good { "Agents can make changes" } else { "" };
    let differs = if let (Row::Agent(which), Some(home)) = (row, here(d)) {
        agent(d, which).map_or("", |it| may_one::differs(d, home, &it.name))
    } else {
        ""
    };
    let through = place_of.needs.filter(|_| place_of.at == works::Where::There && gone.is_none());
    let through = through.or(elsewhere.filter(|_| ours && gone.is_none()));
    let through = through.map(|at| format!("on {}", d.nick(at)));
    let away = gone.as_ref().map(Absent::says);
    let action = it.does.as_ref().map(|(words, does)| {
        let does = does.clone();
        (words.to_string(), press(move |n| act(n, row, &does)) as Press)
    });
    let also = it.also.as_ref().map(|(words, does)| {
        let does = does.clone();
        (*words, press(move |n| act(n, row, &does)))
    });
    // When it is the same as the name, that stands there already.
    let short = |nick: &str| if nick == title { "Short name".into() } else { format!("Short name: {nick}") };
    let action = action.or_else(|| {
        let at = computer(d, row)?;
        let does = press(move |n| {
            links(n, |page, _| page.open = Some(At::Connected(row)));
            super::write(n, Field::Nick(at));
        });
        Some((short(&d.nick(at)), does))
    });
    // Whose sign-in it is can be changed where one sees that there is one.
    let action = action.or_else(|| {
        let (Row::Agent(which), Some(on)) = (row, here(d)) else { return None };
        let agent = agent(d, which).filter(|_| good && ours)?;
        if programs::takes_others(&agent.name) {
            return Some(("Add a plan".into(), press(move |n| offers(n, which, row))));
        }
        let agent = agent.accounts.as_ref().map(|_| agent.name.clone())?;
        let under = format!("does-{}", id_of(row));
        let does = press(move |n| {
            accounts::open(n, on, agent.clone(), Under::Row { pressed: under.clone(), wide: accounts::WIDE }, None)
        });
        Some((accounts::SWITCH.into(), does))
    });
    let what = match row {
        Row::Agent(at) => agent(d, at).map(|it| What::Agent(it.name.clone())),
        Row::Server(id) => Some(What::Server(id)),
        Row::GitHub => Some(What::GitHub),
        _ => None,
    };
    let later = what.and_then(|it| d.says_later(&it)).unwrap_or_default();
    // What is missing says the press already, and by the name that one gets it under.
    let gets = it.does.as_ref().filter(|_| it.bad).and_then(|(words, _)| words.strip_prefix("Get "));
    // What is wrong on another computer says on which.
    let whose =
        elsewhere.filter(|_| it.bad && gone.is_none()).map(|at| format!("{}: ", d.nick(at))).unwrap_or_default();
    // GitHub is no server, and says there only that it is signed in.
    let what = known.filter(|_| good && ours && server.is_none()).map(|it| it.what.to_owned());
    Line {
        at: At::Connected(row),
        about: gets.map_or_else(|| format!("{whose}{}", seen(&it.about)), |it| format!("Needs {it}")),
        mark: match row {
            _ if waits => Mark::Waits,
            Row::Computer(at) if d.absent(at).is_some() => {
                let it = d.absent(at);
                Mark::Away(it.as_ref().map(|it| it.made).unwrap_or_default(), it.is_some_and(|it| it.silent))
            }
            _ => picture(d, row, known),
        },
        told: gets.map(|it| format!("Needs {it}")).or(what).unwrap_or_else(|| it.about.clone()),
        whose: address,
        // In the list there is room for the first one alone.
        ends: [later, away.or(through).unwrap_or_default(), writes.into(), differs.into(), state]
            .into_iter()
            .filter(|it| !it.is_empty())
            .collect(),
        silent: it.silent,
        had: match row {
            Row::Computer(at) => d.own_computers().iter().find(|it| it.0 == at).and_then(|it| it.1.version),
            _ => None,
        }
        .unwrap_or_default()
        .to_owned(),
        // One that is away or asleep is not broken.
        bad: it.bad && row.group() < 2,
        signs: it.does.as_ref().is_some_and(|(_, does)| !matches!(does, Does::Page(_) | Does::Look)),
        asked: asking(d, row),
        goes: goes(d, page, row),
        idle: it.idle,
        just,
        name: title,
        act: action,
        also: also.map(|(words, does)| (words.to_owned(), does)),
    }
}

/// The second line: what was seen, when, and what else one can do.
pub(super) fn more(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, row: Row, it: &Stands) -> NodeId {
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
                <div>{|doc: &mut Document, node| super::row::field(Field::Nick(at), "Up to 10 characters. Leave empty for the default", &d.nick(at))(doc, node)}</div>
            }
            // A check may finish during a press. Its report grows below the buttons.
            if let Row::Agent(which) = row { <div>{|doc: &mut Document, at| { let (first, rest) = of_agent(d, which, &page.connected.alone(d, row)); ways_more(doc, at, format!("more-{}", id_of(row)), &first, &rest) }}</div> }
            if let (Row::Computer(at), Some(road)) = (row, &road) { <div>{|doc: &mut Document, node| carries::of(doc, node, nova, at, road)}</div> }
            if row == Row::This { <div>{|doc: &mut Document, at| carries::on_this(doc, at, nova)}</div> }
            if let Some(road) = &road { <div>{|doc: &mut Document, at| devices::removes(doc, at, nova, road)}</div> }
            if let Some((words, when)) = &said {
                // Of what works the row has said it.
                if !words.is_empty() && (it.bad || it.idle) { <p>{words}</p> }
                <p class="connected-when">{when}</p>
            }
            if let Some(server) = server { <div>{|doc: &mut Document, at| of_server(doc, at, nova, page, server, it, (said.is_none(), true))}</div> }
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
pub(super) fn begins(d: &Desk, at: usize) -> bool {
    agent(d, at).is_some_and(|it| here(d).and_then(|h| d.begins_with(h)) == Some(&*it.name))
}

/// What else one can do about an agent: what one comes for, and the rest.
pub(super) fn of_agent(d: &Desk, at: usize, stands: &Stands) -> (Vec<Way>, Vec<(Icon, Way)>) {
    let Some(it) = agent(d, at) else { return (vec![], vec![]) };
    // After Add the row can already say signed in while the list still lacks the version.
    let there = it.version.is_some() || (!stands.idle && !stands.bad);
    let (mut first, mut ways) = (vec![], vec![]);
    if there && !stands.bad && !begins(d, at) {
        let name = it.name.clone();
        first.push(way("usual", "Use for new sessions", move |n| {
            links(n, |_, d| {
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
            let (name, home) = (it.name.clone(), here(d));
            let uses = it.accounts.as_ref().map_or(String::new(), |it| it.uses.clone());
            let leaves = move |n: &mut Nova| match home {
                Some(home) => accounts::signs_out(n, home, &name, &uses, &out),
                None => first::go(n, &out),
            };
            ways.push((Icon::X, way("sign-out", "Sign out", leaves)));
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
            way("program", if there { "Choose another app" } else { "Locate app" }, move |n| choose(n, at)),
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
        let (name, label) = (it.name.clone(), it.label.clone());
        first.push(way("remove", "Remove", move |n| accounts::forgets(n, &name, &label)));
    }
    (first, ways)
}

/// What agents may do there, and what Nova does where the person presses. Each with what stands before it.
const MAYS: [(May, &str, &str); 3] = [
    (May::Reads, "reads", "Read-only"),
    (May::Presses, "presses", "Only actions I click"),
    (May::Agents, "agents-may", "Make changes"),
];

/// What one switches there: its words, its name for the code and for who hears it, whether it is on, and a line under it.
type Turn = (String, String, String, bool, Rc<dyn Fn(&mut Nova)>, Option<String>);

pub(super) fn of_server(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    page: &Page,
    it: &Server,
    stands: &Stands,
    // Whether nobody has said yet why it does not work, and whether it is the one that is open: the same one on another
    // computer says only what is its own.
    (unasked, whole): (bool, bool),
) -> NodeId {
    let d = &nova.desk;
    let (id, name, mailbox) = (it.id, &it.name, it.reach.mailbox());
    let why = if let (Works::No(why), true) = (&it.works, unasked) {
        Some(why).filter(|w| stands.about != **w)
    } else {
        None
    };
    let what = if mailbox.is_some() { "The password is".into() } else { it.keys.join(", ") };
    let tools = mailbox.is_none() && !it.tools.is_empty();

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
    let mut works = vec![(
        "In use".to_owned(),
        format!("switch-{id}"),
        name.clone(),
        it.on,
        does(DoServer::Switch { id, on: !it.on }),
        None,
    )];
    let (mut asks, mut inbox) = (vec![], vec![]);
    if let Some(on) = it.mail {
        let (heard, brings) =
            (format!("Show updates from {name} in the Inbox"), nova_desk::brings::says(it).filter(|_| on));
        inbox.push((
            "Show updates in the Inbox".to_owned(),
            format!("mail-{id}"),
            heard,
            on,
            does(DoServer::Mail { id, on: !on }),
            brings,
        ));
    }
    if it.reach.is_own() {
        let on = it.agents;
        let heard = format!("Let agents read {}", mailbox.unwrap_or(name));
        let (whose, about) = if mailbox.is_some() {
            (&READS_MAIL, LETTERS)
        } else {
            (&READS, goes::from(nova_model::brain::Kind::Message))
        };
        asks.push((
            "Let agents read it".to_owned(),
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
        inbox.push((
            words.into(),
            format!("thinks-{id}"),
            format!("{words}, {name}"),
            on,
            lets(whose, !on, DoServer::Thinks { id, on: !on }),
            Some(LETTERS.to_owned()),
        ));
    }
    // All that a yes there means, for who points at it.
    let whole_of = |key: &str| match key.split('-').next() {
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
        works.push((
            words::plain_project(to.name).to_owned(),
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
        let again = way("try", "Try again", move |n| links(n, |_, d| ask(d, Row::Server(id))));
        // What works needs that only when somebody doubts it.
        if it.works == Works::Yes { rest.push((Icon::RefreshCw, again)) } else { first.push(again) }
    }
    if it.login == Some(Login::Saved) {
        let (row, called) = (Row::Server(id), services::known(it).map_or(&**name, |it| it.name).to_owned());
        let sign = if let Mark::Is(_, icon) = picture(d, row, known(d, row)) { icon } else { Icon::Plug };
        let (at, leaves) = (d.host_of(id.0), does(DoServer::SignOut { id }));
        let asks = move |n: &mut Nova| {
            let (Some(at), leaves) = (at, leaves.clone()) else { return leaves(n) };
            let (what, name) = (What::Server(id), called.clone());
            let it = Out { at, what, sign, name, line: String::new(), always: false };
            out::asks(n, it, move |n, said| {
                said.goes(n);
                leaves(n);
            });
        };
        rest.push((Icon::X, way("sign-out", "Sign out", asks)));
    }
    if let Some(address) = mailbox.map(str::to_owned) {
        rest.push((Icon::Pencil, way("password", "Change password", move |n| again(n, &address))));
    }
    if !it.brings.is_empty() {
        let text = nova_desk::brings::report(it);
        rest.push((Icon::Copy, way("copy", "Copy results", move |n| copy(n, text.clone()))));
    }
    // What came with a plugin goes with it.
    if plugin_of(d, Row::Server(id)).is_none() {
        first.push(way("remove", "Remove", move |n| links(n, |page, d| page.remove_server(d, id))));
    }
    let segment = |doc: &mut Document, at: NodeId| {
        if mays.is_empty() {
            return at;
        }
        let heard = format!("What agents can do in {}", services::known(it).map_or(&**name, |it| it.name));
        let all = mays.iter().map(|(may, key, words)| (format!("{key}-{id}"), (*words).into(), *may));
        ui!(retain doc, at =>
            <div class="connected-line tool-may"><span>"Agents"</span>
                {|doc: &mut Document, at| several(doc, at, &heard, "several", all.clone(), it.may(), move |n, may| connect::may(n, id, may))}
            </div>
        )
    };
    let lines = |doc: &mut Document, at: NodeId, all: &[Turn]| {
        ui!(retain doc, at =>
            <div class="centre-says">for (words, key, heard, on, does, under) in all.iter(), key = key.clone() {
                <div class="centre-says" title={whole_of(key)}>
                    {|doc: &mut Document, at| { let does = Rc::clone(does); switch_line(doc, at, "connected-line", (words, None), (key, heard), *on, move |n| does(n)) }}
                    if let Some(under) = under { <p class="connected-when">{under}</p> }
                </div>
            }</div>
        )
    };
    ui!(retain doc, at =>
        <div class="centre-says">
            if let Some(why) = why { <p>{why}</p> }
            if whole { <div>{|doc: &mut Document, at| service::used(doc, at, d, it)}</div> }
            if whole { <div>{|doc: &mut Document, at| service::agents(doc, at, nova, page, it)}</div> }
            if !asks.is_empty() { <div>{|doc: &mut Document, at| lines(doc, at, &asks)}</div> }
            if tools { <div>{|doc: &mut Document, at| service::tools(doc, at, page, it, segment)}</div> }
            else { <div>{|doc: &mut Document, at| segment(doc, at)}</div> }
            if !inbox.is_empty() { <div><h3>"Inbox"</h3>{|doc: &mut Document, at| lines(doc, at, &inbox)}</div> }
            <div class="use-in"><h3>"Available in"</h3>{|doc: &mut Document, at| lines(doc, at, &works)}</div>
            if !it.keys.is_empty() { <p class="connected-when">{format!("{what} stored securely on this computer")}</p> }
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
            Mark::Waits | Mark::Away(..) => None,
        };
        assert_eq!((sign(1), sign(2)), (Some(Icon::Phone), Some(marks::computer(Default::default()))));
    }
}
