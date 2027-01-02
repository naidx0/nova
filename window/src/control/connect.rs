//! What one wants connected, said in one field: a name, a link, an address for mail or a whole setup text. Below it stand
//! the services that most people use. From the press on, everything goes by itself up to the row with its tick, and only
//! the "Allow" of the service is the person's.

use nova_desk::adds::Step;
use nova_desk::connected::{Does, Row};
use nova_desk::services::{self, Service, Way};
use nova_desk::works::{self, Want};
use nova_desk::{Added, Desk, HERE, known};
use nova_host::Looked;
use nova_model::servers::{AskServer, DoServer, Login, May, Reach, SLACK_APP, Works, is_address, is_slack};
use nova_model::{Server, ServerId, ThingId};
use stencil_ui::input::FieldIdentity;
use stencil_ui::{Document, Event, Key, NodeId, ui};
use stencil_window::system::{OpenDialog, Pick};

use super::{At, Links, List, Page, connected, links, open, plus, shop, skills};
use crate::first;
use crate::float::{Ask, Yes};
use crate::nova::Nova;
use crate::pages::{allow, makes, signed, slack};
use crate::press::{hand, press, taken, typing};
use crate::start::Icon;

/// The one field.
pub const FIELD: &str = "connect";
/// So many of the best known stand under it.
const MOST: usize = 12;
/// So long a row says that it was just connected, in seconds.
const JUST: f64 = 4.2;

/// How far one is that the person wants connected.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Far {
    New,
    /// The browser was asked for.
    Asked,
    /// The person is at the service.
    Waits,
}

#[derive(Default)]
pub struct Plugs {
    /// What is typed. There may be a key in it, so it goes with the page and is kept nowhere.
    pub words: String,
    /// What stood there when it was sent off. Who types on meanwhile keeps that.
    sent: String,
    toggled: Vec<usize>,
    /// What somebody just added stands in the list and says there how far it is, so the page shows that.
    pub came: bool,
    /// Somebody came back to add the next one while it was still on its way, and stays there.
    pub stays: bool,
    wants: Vec<(ServerId, Far)>,
    /// The plugin that somebody just added, by its name, until it is said of all that came with it whether it works.
    plugin: Option<String>,
    just: Vec<(ServerId, f64)>,
    /// The same of an agent, by its name.
    signed: Vec<(String, f64)>,
    /// These work since the last look, so they go up in the list.
    ups: Vec<ServerId>,
    /// Pressed in a talk: which one, for what service, and whether nobody there waits for it.
    by: Vec<(ThingId, &'static Service, bool)>,
    /// The person is at these in their other browser, and Nova comes to the front when they are done there.
    outside: Vec<ServerId>,
    /// Asked in the middle, and the person said yes: it waits there for how it ends.
    yes: Option<(For, Yes)>,
    /// The popup in which something is written.
    pub asked: Option<u64>,
}

/// What the person said yes to.
#[derive(Clone, Copy)]
pub enum For {
    Service(&'static Service),
    /// A text that was pasted.
    Pasted,
    /// What was written in the popup itself: an address, a password, a key.
    Written,
}

/// How far one is that was pressed in a talk.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum How {
    Offers,
    Waits,
    There,
}

/// What Enter would do with what is typed.
enum Offer {
    Plugin,
    Service(&'static Service),
    /// A repository on GitHub: what is in it is shown first.
    Skills,
    /// An address that nobody of ours knows, and its place.
    Place(String),
    Mail,
    /// A website, by its address or its name, and what it is called.
    Site(String),
    /// A command or a config. What it does is shown first.
    Setup,
}

fn unquoted(words: &str) -> &str {
    for mark in ['"', '\''] {
        if let Some(path) = words.strip_prefix(mark).and_then(|s| s.strip_suffix(mark)) {
            return path;
        }
    }
    words
}

impl Offer {
    fn of(d: &Desk, words: &str) -> Option<Self> {
        let words = words.trim();
        if words.is_empty() {
            None
        } else if std::path::Path::new(unquoted(words)).is_absolute() {
            Some(Self::Plugin)
        } else if is_address(words) {
            Some(Self::Mail)
        } else if skills::is_link(words) {
            Some(Self::Skills)
        } else if let Some(rest) = words.strip_prefix("https://").or_else(|| words.strip_prefix("http://")) {
            let place = rest.split(['/', '?', '#']).next().unwrap_or_default();
            services::by_link(words).map(Self::Service).or_else(|| {
                (!place.is_empty()).then(|| Self::Place(place.rsplit('@').next().unwrap_or_default().to_owned()))
            })
        } else if is_setup(words) {
            Some(Self::Setup)
        } else {
            let site = || services::find(words).is_empty().then(|| signed::named(words)).flatten().map(Self::Site);
            free(d, words).first().copied().map(Self::Service).or_else(site)
        }
    }

    /// What the button says. Without one there is nothing to press.
    fn press(&self) -> Option<String> {
        Some(match self {
            Self::Service(it) if it.no().is_some() => return None,
            Self::Service(it) => format!("Connect {}", it.name),
            Self::Place(place) => format!("Connect {place}"),
            Self::Plugin => "Preview plugin".into(),
            Self::Skills => "Search for skills".into(),
            Self::Mail => "Connect this mailbox".into(),
            Self::Site(name) => format!("Open {name}"),
            Self::Setup => "Show".into(),
        })
    }
}

/// It lets Nova in only through an app of the person's own, which is made there first.
fn wants_app(it: &Service) -> bool {
    SLACK_APP.is_empty() && matches!(it.way, Way::At(url) if is_slack(url))
}

fn server_of<'a>(d: &'a Desk, service: &Service) -> Option<&'a Server> {
    d.servers().into_iter().find(|it| service.is(it))
}

/// A command as one copies it from a page, or a config. One word alone is a name.
fn is_setup(words: &str) -> bool {
    const RUNS: &[&str] = &[
        "npx", "uvx", "uv", "node", "python", "python3", "docker", "bunx", "bun", "deno", "pipx", "pnpm", "env", "cmd",
        "claude", "codex", "code",
    ];
    if words.starts_with(['{', '"', '`']) || words.starts_with("$ ") {
        return true;
    }
    let Some((first, _)) = words.split_once(char::is_whitespace) else { return false };
    RUNS.contains(&first.trim_end_matches(".exe").trim_end_matches(".cmd")) || first.contains(['/', '\\', '='])
}

/// Those that fit and are not connected yet. Whether GitHub is only shows after a moment, so it is offered by its name and
/// not among the first: nothing moves away under the pointer.
pub(super) fn has(d: &Desk, it: &Service) -> bool {
    match it.way {
        Way::GitHub => connected::github(d),
        _ => d.servers().iter().any(|server| it.is(server)),
    }
}

pub(super) fn free(d: &Desk, words: &str) -> Vec<&'static Service> {
    let free = |it: &&Service| !has(d, it) && !(words.is_empty() && it.way == Way::GitHub);
    services::find(words).into_iter().filter(free).collect()
}

/// Those that one can begin to connect by a word of their name.
pub fn by_name(d: &Desk, words: &str) -> Vec<&'static Service> {
    let named = |it: &&Service| it.name.to_lowercase().split(' ').any(|word| word.starts_with(words));
    free(d, words).into_iter().filter(|it| named(it) && it.no().is_none()).collect()
}

/// The picture of a service. Who has none that may be used is a plug.
pub fn mark(it: &Service) -> Icon {
    mark_of(it.key)
}

pub fn mark_of(key: &str) -> Icon {
    let name = format!("service-{key}");
    Icon::ALL.iter().copied().find(|icon| icon.name() == name).unwrap_or(Icon::Plug)
}

/// Something that is no service was just added: its line stands in the list, so the page shows that.
pub fn came(nova: &mut Nova) {
    links(nova, |page, _| page.plugs.came = true);
}

impl Plugs {
    /// The page is gone, and with it what was typed. What is on its way goes on.
    pub fn leave(&mut self) -> Self {
        let Self { wants, plugin, just, signed, by, outside, yes, asked, .. } = std::mem::take(self);
        Self { wants, plugin, just, signed, by, outside, yes, asked, ..Self::default() }
    }

    /// They are there, and the person wants them to work.
    pub fn came(&mut self, ids: &[ServerId]) {
        if self.words == self.sent {
            self.words.clear();
        }
        self.wants.extend(ids.iter().map(|id| (*id, Far::New)));
        self.came |= !ids.is_empty() && !std::mem::take(&mut self.stays);
    }

    /// Somebody connected it here, and it is not said yet whether it works.
    pub fn is_coming(&self, d: &Desk, at: At) -> bool {
        match at {
            At::Connected(Row::Server(id)) => self.wants.iter().any(|it| it.0 == id),
            At::Plugin(id) => self.plugin_of(d).is_some_and(|it| it.id == id),
            _ => false,
        }
    }

    fn plugin_of(&self, d: &Desk) -> Option<works::Plugged> {
        let name = self.plugin.as_ref()?;
        works::plugins(d).into_iter().find(|it| it.name == *name)
    }

    /// Nothing of the plugin that was just added is tried any longer.
    fn plugin_stands(&self, d: &Desk) -> bool {
        let tried = |id: &ServerId| d.server(*id).is_some_and(|it| it.works != Works::Trying);
        self.plugin_of(d).is_some_and(|it| it.servers.iter().all(tried))
    }

    pub fn is_just(&self, id: ServerId) -> bool {
        self.just.iter().any(|(it, _)| *it == id)
    }

    pub fn is_signed(&self, agent: &str) -> bool {
        self.signed.iter().any(|(it, _)| it == agent)
    }

    pub fn signs(&mut self, agent: &str, clock: f64) {
        self.signed.retain(|(it, _)| it != agent);
        self.signed.push((agent.into(), clock + JUST));
    }

    /// Those that work since the last look.
    pub fn ups(&mut self) -> Vec<ServerId> {
        std::mem::take(&mut self.ups)
    }

    /// Where one goes on to, or that it is over.
    fn next(d: &Desk, id: ServerId, far: Far) -> Option<Option<Far>> {
        let Some(it) = d.server(id).filter(|it| it.on) else { return Some(None) };
        let asks = it.asks();
        match (far, it.login, &it.works) {
            (Far::New, ..) if asks => Some(Some(Far::Asked)),
            (Far::Asked, ..) if asks => None,
            (_, None | Some(Login::Saved), Works::Yes) => Some(None),
            (Far::Asked, Some(Login::Waiting), _) => Some(Some(Far::Waits)),
            // The row says why.
            (Far::Waits, ..) if asks => Some(None),
            (_, None | Some(Login::Saved), Works::No(_)) => Some(None),
            _ => None,
        }
    }

    fn due(&self, d: &Desk, clock: f64) -> bool {
        self.just.iter().map(|it| it.1).chain(self.signed.iter().map(|it| it.1)).any(|until| clock >= until)
            || self.wants.iter().any(|(id, far)| Self::next(d, *id, *far).is_some())
            || self.plugin_stands(d)
    }

    /// Gives whether somebody came back from the browser and it works, and the talks that waited for one that is there now.
    fn turn(&mut self, d: &mut Desk, clock: f64) -> (bool, Vec<(ThingId, &'static Service)>) {
        self.just.retain(|(_, until)| clock < *until);
        self.signed.retain(|(_, until)| clock < *until);
        if self.plugin_stands(d) {
            self.plugin = None;
        }
        let (mut back, mut on) = (false, vec![]);
        for (id, far) in std::mem::take(&mut self.wants) {
            let Some(next) = Self::next(d, id, far) else {
                self.wants.push((id, far));
                continue;
            };
            if next == Some(Far::Asked) {
                d.sign_in(id, HERE);
            }
            if let Some(far) = next {
                self.wants.push((id, far));
            } else if d.server(id).is_some_and(|it| it.on && it.works == Works::Yes) {
                back |= self.outside.contains(&id);
                self.outside.retain(|it| *it != id);
                self.just.push((id, clock + JUST));
                self.ups.push(id);
                on.extend(
                    self.by
                        .iter()
                        .filter(|(_, it, typed)| !typed && d.server(id).is_some_and(|at| it.is(at)))
                        .map(|(thing, it, _)| (*thing, *it)),
                );
            }
        }
        // Nobody waits any longer: it was said that it is there, or it did not come to that.
        let refused = matches!(d.added, Some(Added::No(_)));
        let (wants, just) = (&self.wants, &self.just);
        self.by.retain(|(_, service, _)| {
            server_of(d, service).map_or(!refused, |it| {
                wants.iter().any(|(id, _)| *id == it.id) || just.iter().any(|(id, _)| *id == it.id)
            })
        });
        (back, on)
    }

    fn by_of(&self, thing: ThingId) -> Option<(&'static Service, bool)> {
        self.by.iter().find(|(it, ..)| *it == thing).map(|(_, it, typed)| (*it, *typed))
    }
}

/// Before each picture, whatever is in front. Gives when it has to be looked at again though nothing happens.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    // One that nobody pressed for waits with its page until nobody writes.
    let itself = nova.desk.next_visit().is_some_and(|id| first::round::began_itself(nova, id));
    let rests = Some(first::round::rests_at(nova)).filter(|at| itself && nova.clock < *at);
    while rests.is_none()
        && let Some((id, visit)) = nova.desk.take_visit()
    {
        // The page of the service is next, so nothing stands in front of it. Its row says the rest.
        if let Some((_, yes)) = take_yes(nova) {
            yes.leaves(nova);
        }
        goes(nova, id, visit.0);
    }
    let clock = nova.clock;
    let due = {
        let page = nova.see::<Links>().0.borrow();
        page.connected.adds.due(&nova.desk) || page.plugs.due(&nova.desk, clock)
    };
    if due {
        let talks = !nova.see::<Links>().0.borrow().plugs.by.is_empty();
        let (back, on) = links(nova, |page, d| {
            let how = page.plugs.turn(d, clock);
            for id in page.plugs.ups() {
                page.connected.goes_up(d, &Want::Server(id));
                page.rises.set(true);
            }
            how
        });
        if back {
            nova.system(|host| host.activate_app());
        }
        if talks && let Some(Added::No(why)) = nova.desk.added.clone() {
            nova.tell(why);
        }
        for (thing, service) in on {
            // One that still works finds it by itself, and one whose message waits for its plan does once that is open.
            if nova.desk.thing(thing).is_some_and(|it| !it.waits_for_plan()) && !nova.desk.running().contains(&thing) {
                nova.say_to(thing, &format!("{} is connected now. Go on.", service.name));
            }
        }
    }
    if let Some(how) = yes_ends(nova)
        && let Some((what, yes)) = take_yes(nova)
    {
        match how {
            Err(why) if matches!(what, For::Written) => connected::asks_again(nova, yes, why),
            how => yes.ends(nova, how),
        }
    }
    connected::asks_no_more(nova);
    let plugs = &nova.see::<Links>().0.borrow().plugs;
    plugs.just.iter().map(|it| it.1).chain(plugs.signed.iter().map(|it| it.1)).chain(rests).reduce(f64::min)
}

fn take_yes(nova: &Nova) -> Option<(For, Yes)> {
    nova.see::<Links>().0.borrow_mut().plugs.yes.take()
}

/// How it ended with the one that the person said yes to. Nothing: it is on its way.
fn yes_ends(nova: &Nova) -> Option<Result<(), String>> {
    let page = nova.see::<Links>().0.borrow();
    let For::Service(service) = page.plugs.yes.as_ref()?.0 else { return added(&nova.desk, &page) };
    if let Some(Added::No(why)) = &nova.desk.added {
        return Some(Err(why.clone()));
    }
    let home = nova_desk::connected::here(&nova.desk)?;
    let it = nova.desk.servers().into_iter().find(|it| nova.desk.host_of(it.id.0) == Some(home) && service.is(it))?;
    if page.plugs.is_just(it.id) {
        return Some(Ok(()));
    }
    let waits = page.plugs.wants.iter().any(|(id, _)| *id == it.id);
    (!waits && matches!(it.works, Works::No(_)))
        .then(|| Err(page.connected.stands(&nova.desk, Row::Server(it.id)).about))
}

/// The same for what came as a text: each one in it answers.
fn added(d: &Desk, page: &Page) -> Option<Result<(), String>> {
    let ids = match d.added.as_ref()? {
        Added::There(ids) => ids,
        Added::No(why) => return Some(Err(why.clone())),
        _ => return None,
    };
    let all: Vec<_> = ids.iter().filter_map(|id| d.server(*id)).collect();
    if all.len() < ids.len()
        || all.iter().any(|it| it.works == Works::Trying)
        || page.plugs.wants.iter().any(|(id, _)| ids.contains(id))
    {
        return None;
    }
    let bad = all.iter().find(|it| matches!(it.works, Works::No(_)));
    Some(bad.map_or(Ok(()), |it| Err(page.connected.stands(d, Row::Server(it.id)).about)))
}

/// To the page of the service: in Nova's own browser, and where that is not there in the person's other one.
fn goes(nova: &mut Nova, id: ServerId, url: String) {
    let is_known = url.starts_with("https://") || url.starts_with("http://127.0.0.1:");
    if !is_known || !allow::opens(nova, id, &url) {
        outside(nova, id, url);
    }
}

/// The person closed the page of the service. Nobody waits for it any more, and its row says so.
pub fn shut(nova: &mut Nova, id: ServerId) {
    links(nova, |page, d| {
        page.plugs.wants.retain(|(it, _)| *it != id);
        page.plugs.by.retain(|(_, service, _)| !d.server(id).is_some_and(|it| service.is(it)));
        d.shuts_allow(id);
    });
}

pub fn outside(nova: &mut Nova, id: ServerId, url: String) {
    let failed = move |n: &mut Nova| {
        n.act(|d| d.do_server(DoServer::SignOut { id }));
        n.tell("Couldn't open a browser. Try again");
    };
    if url.starts_with("https://") || url.starts_with("http://127.0.0.1:") {
        links(nova, |page, _| page.plugs.outside.push(id));
        nova.browse(url, failed)
    } else {
        failed(nova)
    }
}

pub fn sign_in(nova: &mut Nova, id: ServerId) {
    links(nova, |page, d| {
        page.plugs.wants.retain(|(it, _)| *it != id);
        page.plugs.wants.push((id, Far::Asked));
        d.sign_in(id, HERE);
    });
}

/// The part of this computer in a service that somebody signs in to here.
fn ours(d: &Desk, want: &Want) -> Option<ServerId> {
    let Some(Row::Server(id)) = works::row_of(d, want) else { return None };
    (d.host_of(id.0) == nova_desk::connected::here(d)).then_some(id)
}

/// Whether this one is that part.
pub fn is_ours(d: &Desk, want: &Want, id: ServerId) -> bool {
    ours(d, want) == Some(id)
}

/// The person is at it, or the service is asked.
pub fn goes_on(nova: &Nova, want: &Want) -> bool {
    let page = nova.see::<Links>().0.borrow();
    let its = ours(&nova.desk, want).and_then(|id| nova.desk.server(id));
    nova.asks_something()
        || page.plugs.yes.is_some()
        || nova.desk.added == Some(Added::Asked)
        || its.is_some_and(|it| {
            it.login == Some(Login::Waiting)
                || it.on && it.works == Works::Trying
                || page.plugs.wants.iter().any(|(id, _)| *id == it.id)
        })
}

/// Why it does not work, when it was not the person who closed its page.
pub fn why(nova: &Nova, want: &Want) -> Option<String> {
    let id = ours(&nova.desk, want)?;
    let it = nova.see::<Links>().0.borrow().connected.alone(&nova.desk, Row::Server(id));
    (it.bad && !matches!(it.does, Some((_, Does::SignIn(_))))).then_some(it.about)
}

/// Nobody waits for it any more, and what stands there for it goes.
pub fn gives_up(nova: &mut Nova, want: &Want) {
    if let Some((_, yes)) = take_yes(nova) {
        yes.leaves(nova);
    } else if nova.asks_something() {
        nova.shut_over();
    }
    let Some(id) = ours(&nova.desk, want) else { return };
    let waits = nova.desk.server(id).is_some_and(|it| it.login == Some(Login::Waiting));
    links(nova, |page, d| {
        page.plugs.wants.retain(|(it, _)| *it != id);
        if waits {
            d.do_server(DoServer::SignOut { id });
        }
    });
}

/// What Nova does there. Where the service keeps the right to change things apart, its sign-in begins at once.
pub fn may(nova: &mut Nova, id: ServerId, may: May) {
    let asks = |n: &Nova| n.desk.server(id).is_some_and(Server::asks);
    let before = asks(nova);
    nova.act(|d| d.do_server(DoServer::May { id, may }));
    if !before && asks(nova) {
        sign_in(nova, id);
    }
}

/// The press in a talk. One stays there. Nobody there waits for what was only typed, or chosen from the plus.
pub fn connect_in(nova: &mut Nova, thing: ThingId, service: &'static Service) {
    if service.way == Way::Mailbox {
        return connect(nova, service);
    }
    let there = nova.desk.lacks(thing).filter(|it| it.service == service);
    let typed = there.as_ref().is_none_or(|it| it.typed);
    links(nova, |page, d| {
        d.added = None;
        page.plugs.by.retain(|(it, ..)| *it != thing);
        page.plugs.by.push((thing, service, typed));
    });
    match there.and_then(|it| it.server) {
        Some(id) => sign_in(nova, id),
        // The press there was the yes.
        None => starts(nova, service),
    }
    nova.focus_box();
}

pub fn cancel_in(nova: &mut Nova, thing: ThingId) {
    let service = nova.see::<Links>().0.borrow().plugs.by_of(thing).map(|(it, _)| it);
    let server = service.and_then(|service| server_of(&nova.desk, service)).map(|it| it.id);
    links(nova, |page, d| {
        page.plugs.by.retain(|(it, ..)| *it != thing);
        // Another talk waits for the same sign-in.
        let others = page.plugs.by.iter().any(|(at, it, _)| Some(*it) == service && d.thing(*at).is_some());
        if let Some(id) = server.filter(|_| !others) {
            page.plugs.wants.retain(|(it, _)| *it != id);
            d.do_server(DoServer::SignOut { id });
        }
    });
    nova.focus_box();
}

/// What was pressed in this talk, how far it is, and one line about that.
pub fn how(nova: &Nova, thing: ThingId) -> Option<(&'static Service, How, String)> {
    let page = nova.see::<Links>().0.borrow();
    let (service, typed) = page.plugs.by_of(thing)?;
    let (how, says) = match server_of(&nova.desk, service) {
        Some(it) if page.plugs.is_just(it.id) => {
            let says = match it.usable() {
                0 if !it.tools.is_empty() => "Allow changes in Connections".into(),
                1 => "1 tool.".into(),
                many => format!("{many} tools."),
            };
            (
                How::There,
                if typed || it.usable() == 0 {
                    says
                } else {
                    format!("{says} The session continues where it stopped.")
                },
            )
        }
        Some(it) if it.login == Some(Login::Waiting) => {
            (How::Waits, nova_desk::connected::allows(&nova.desk, it).into())
        }
        _ => (How::Waits, "Connecting".into()),
    };
    Some((service, how, says))
}

/// What went wrong with it the last time. That one has to sign in says the button.
pub fn trouble(nova: &Nova, id: ServerId) -> Option<String> {
    let page = nova.see::<Links>().0.borrow();
    let about = page.connected.stands(&nova.desk, Row::Server(id)).about;
    Some(about).filter(|it| it != "Not signed in")
}

/// The page with the keyboard in its field, from wherever one is.
pub fn begin(nova: &mut Nova) {
    open(nova, List::Connected);
    shop::to(nova, shop::Side::Add);
    nova.focus_on(FIELD, None);
}

pub fn typed(nova: &mut Nova, text: &str) {
    links(nova, |page, d| {
        page.skills.look = None;
        page.plugs.toggled.clear();
        page.plugs.words = text.into();
        // What was wrong before was about other words.
        page.connected.adds.go(d, Step::No);
    });
}

/// A chosen folder follows the same preview and explicit selection as a pasted path.
pub fn plugin_folder(nova: &mut Nova) {
    let dialog = OpenDialog { pick: Pick::Directories, ..OpenDialog::default() };
    nova.choose(dialog, |n, all| {
        let Some(folder) = all.first() else { return };
        let Some(path) = folder.to_str() else {
            return n.tell("Nova can't read this folder's name. Choose another folder.");
        };
        if connected::asks_now(n) {
            return n.tell("Another connection is being added. Try again in a moment");
        }
        begin(n);
        typed(n, &format!("\"{path}\""));
        n.act(|d| d.ask_server(AskServer::Preview { folder: path.into() }));
    });
}

/// A separate connection on this computer, including while the other computer is online.
pub fn here(nova: &mut Nova, id: ServerId) {
    let Some(it) = nova.desk.server(id) else { return };
    match (services::known(it), &it.reach) {
        (Some(service), Reach::Address(url)) if matches!(service.way, Way::At(default) if default != url) => {
            // A service can have a separate address per project. The catalogue address can grant wider access.
            let text = named(&it.name, url);
            nova.yes_or_no(Ask {
                sign: mark(service),
                title: format!("Connect {}?", service.name),
                line: "Uses the same address as on your other computer. You sign in separately here.".into(),
                yes: "Connect",
                does: Box::new(move |n, yes| waits(n, For::Pasted, yes, |n| plug(n, &text))),
                ..Ask::default()
            });
        }
        (Some(service), _) => connect(nova, service),
        (None, Reach::Address(url)) => {
            let text = named(&it.name, url);
            plug(nova, &text);
        }
        _ => {}
    }
}

/// Under its own name, so that an agent knows it by that.
fn named(name: &str, url: &str) -> String {
    serde_json::json!({"mcpServers": {name: {"url": url}}}).to_string()
}

/// Enter, or the button beside it.
pub fn enter(nova: &mut Nova) {
    let words = nova.see::<Links>().0.borrow().plugs.words.trim().to_owned();
    let mut offer = Offer::of(&nova.desk, &words);
    if matches!(offer, Some(Offer::Plugin)) && is_setup(&words) && !std::path::Path::new(unquoted(&words)).is_dir() {
        offer = Some(Offer::Setup);
    }
    match offer {
        Some(Offer::Service(it)) if it.takes(&words) && !wants_app(it) => plug(nova, &words),
        // Its whole link says it as plainly as a yes, but not to an app of one's own.
        Some(Offer::Service(it)) if words.starts_with("http") && !wants_app(it) => starts(nova, it),
        Some(Offer::Service(it)) => connect(nova, it),
        Some(Offer::Plugin) => links(nova, |p, d| {
            p.plugs.toggled.clear();
            d.ask_server(AskServer::Preview { folder: unquoted(&words).to_owned() });
        }),
        Some(Offer::Skills) => skills::look(nova, &words),
        Some(Offer::Place(_)) => plug(nova, &words),
        Some(Offer::Site(_)) => {
            links(nova, |page, _| page.plugs.words.clear());
            signed::adds(nova, &words);
        }
        Some(Offer::Mail) => {
            links(nova, |page, d| {
                page.plugs.words.clear();
                page.connected.adds.go(d, Step::Mailbox);
                page.connected.adds.enter(d, &words);
            });
            connected::asks(nova, None, None);
        }
        Some(Offer::Setup) => match nova_host::look_at(&words) {
            // Nothing starts here that was not shown.
            Ok(all) if all.iter().any(|it| it.runs.is_some()) => {
                nova.yes_or_no(starts_here(all, move |n, yes| waits(n, For::Pasted, yes, |n| plug(n, &words))));
            }
            Ok(_) => plug(nova, &words),
            Err(why) => links(nova, |_, d| d.added = Some(Added::No(why))),
        },
        None => {}
    }
}

/// Which program starts here, before it does: its whole line.
pub fn starts_here(all: Vec<Looked>, does: impl FnOnce(&mut Nova, Yes) + 'static) -> Ask {
    let runs = |it: &Looked| it.runs.clone().unwrap_or_else(|| it.name.clone());
    Ask {
        sign: Icon::Terminal,
        title: if let [one] = &*all {
            format!("Connect {}?", one.name)
        } else {
            format!("Connect {} services?", all.len())
        },
        line: "Runs a program on this computer".into(),
        code: Some(all.iter().map(runs).collect::<Vec<_>>().join("\n")),
        yes: "Connect",
        does: Box::new(does),
        ..Ask::default()
    }
}

/// It is sent off, and the popup stands until there is an answer to it.
pub fn waits(nova: &mut Nova, what: For, yes: Yes, sends: impl FnOnce(&mut Nova)) {
    if connected::asks_now(nova) {
        // That answer is for another one.
        return yes.ends(nova, Err("Another connection is being added. Try again in a moment".into()));
    }
    links(nova, |page, d| (page.plugs.yes, d.added) = (Some((what, yes)), None));
    sends(nova);
}

/// The person has an app at Slack now, and this is its number.
pub fn through_app(nova: &mut Nova, url: &str, app: &str) {
    let one = serde_json::json!({"url": url, "oauth": {"clientId": app}});
    plug(nova, &serde_json::json!({"mcpServers": {"slack": one}}).to_string());
}

/// Whether a talk that is still there waits for an app of the person's own.
pub fn waits_for_app(nova: &Nova) -> bool {
    let page = nova.see::<Links>().0.borrow();
    page.plugs.by.iter().any(|(at, it, _)| wants_app(it) && nova.desk.thing(*at).is_some())
}

/// They made none, so nobody waits for it in a talk either.
pub fn without_app(nova: &mut Nova) {
    links(nova, |page, _| page.plugs.by.retain(|(_, service, _)| !wants_app(service)));
}

fn plug(nova: &mut Nova, text: &str) {
    links(nova, |page, d| {
        if page.connected.adds.plug(d, text) {
            page.plugs.sent = page.plugs.words.clone();
        }
    });
}

/// One press on its name: one question, with what Nova gets there.
pub fn connect(nova: &mut Nova, it: &'static Service) {
    if !matches!(it.way, Way::At(_)) {
        return starts(nova, it);
    }
    if wants_app(it) {
        nova.yes_or_no(Ask {
            sign: mark(it),
            title: format!("Connect {}?", it.name),
            line: "Uses an app you create. Nova fills in the details".into(),
            yes: "Connect",
            does: Box::new(move |n, yes| {
                yes.leaves(n);
                starts(n, it);
                slack::keeps(n);
            }),
            ..Ask::default()
        });
        return;
    }
    let what = it.what[..1].to_lowercase() + &it.what[1..];
    nova.yes_or_no(Ask {
        sign: mark(it),
        title: format!("Connect {}?", it.name),
        line: format!("Reads {what}"),
        yes: "Connect",
        does: Box::new(move |n, yes| waits(n, For::Service(it), yes, |n| starts(n, it))),
        ..Ask::default()
    });
}

/// The person said yes to it.
fn starts(nova: &mut Nova, it: &'static Service) {
    match it.way {
        Way::At(url) if wants_app(it) => slack::begin(nova, url),
        Way::At(url) => {
            // Who only came with a link has no name of its own.
            plug(nova, &if it.is_met() { url.to_owned() } else { named(it.key, url) });
        }
        // Google says who one is when one signs in there. The address is asked for once a password is there.
        Way::Mailbox => makes::begin(nova, None),
        // It has a row from now on, which says how far it is and has the next press.
        Way::GitHub => {
            let does = links(nova, |page, d| {
                page.connected.github = true;
                page.plugs.came = true;
                page.plugs.words.clear();
                page.connected.stands(d, Row::GitHub).does
            });
            match does {
                Some((_, does)) => connected::act(nova, Row::GitHub, &does),
                None => first::github(nova, known::GITHUB_SIGNS_IN),
            }
        }
        Way::No(_) => {}
    }
}

/// One plain line under the field, and whether something is wrong.
fn says(d: &Desk, page: &Page, offer: Option<&Offer>) -> Option<(String, bool)> {
    let words = page.plugs.words.trim();
    if matches!(offer, Some(Offer::Plugin)) && d.added == Some(Added::Asked) {
        return Some(("Reading the folder".into(), false));
    }
    if let Some((words, bad)) =
        page.connected.adds.came(d).filter(|_| page.connected.adds.asks().is_none() && page.plugs.yes.is_none())
    {
        return Some((words.into(), bad));
    }
    if words.is_empty() {
        return None;
    }
    if page.skills.look.is_some() {
        return skills::says(d, page);
    }
    match offer {
        Some(Offer::Service(it)) if let Some(why) = it.no() => Some((why, false)),
        None => Some(match services::find(words).first() {
            Some(Service { way: Way::GitHub, .. }) if !connected::looked_for_github(d) => {
                ("Checking GitHub".into(), false)
            }
            Some(it) => (format!("{} is connected already.", it.name), false),
            None => ("Not found. Paste its link or command".into(), false),
        }),
        _ => None,
    }
}

/// The one that Enter or a press means, when it is a service that signs in by itself.
pub fn meant(d: &Desk, words: &str) -> Option<&'static Service> {
    match Offer::of(d, words)? {
        Offer::Service(it) if matches!(it.way, Way::At(_)) && !it.takes(words.trim()) => Some(it),
        _ => None,
    }
}

/// `over`: from the plus of this talk, as glass over it.
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, over: Option<ThingId>) -> NodeId {
    let (d, plugs) = (&nova.desk, &page.plugs);
    let id = if over.is_some() { plus::FIELD } else { FIELD };
    let goes = move |n: &mut Nova| if let Some(thing) = over { plus::enter(n, thing) } else { enter(n) };
    let words = plugs.words.trim();
    let offer = Offer::of(d, words);
    let press_it = offer.as_ref().and_then(Offer::press);
    let line = says(d, page, offer.as_ref());
    let selected = |defaults: usize, i| (i < defaults) ^ plugs.toggled.contains(&i);
    let mut field = NodeId::default();
    let hint = if over.is_none() { "Search, or paste a link or command" } else { "Search, or paste a link" };
    let node = ui!(retain doc, at =>
        <div class="plug-top">
            <div class="plug-field">
                <i:search/>
                <input ref={&mut field} id={id} autocomplete="off" placeholder={hint} title="Or paste a skill link, or a plugin with its name" aria-label="Service to connect"
                    on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| typed(n, &text))}
                    on:keydown={move |doc: &mut Document, ev: &mut Event| {
                        match ev.key {
                            Some(Key::Enter) => hand(doc, goes),
                            Some(Key::Escape) if !doc.input_value(ev.current).is_empty() => hand(doc, |n| typed(n, "")),
                            _ => return,
                        }
                        taken(ev);
                    }}/>
                if page.skills.look.is_none() && let Some(says) = &press_it {
                    <button id={format!("{id}-go")} class="act main" on:click={press(goes)}>{says}</button>
                }
            </div>
            if let Some((words, bad)) = &line { <p class="plug-says" class:wrong={*bad} role="status">{words}</p> }
            if matches!(offer, Some(Offer::Plugin)) && let Some(Added::Plugins(list)) = &d.added {
                for plugin in list.iter(), key = plugin.id.to_string() {
                    <div id="plugin-preview" class="plug-looked" role="group" aria-label="Plugin preview">
                        <b>{&plugin.name}</b>
                        for (i, part) in plugin.parts.iter().enumerate(), key = part.clone() {
                            <div class="connected-line"><code style="flex: 1; min-width: 0">{part}</code>{|doc: &mut Document, at| {
                                super::row::switch(doc, at, &format!("plugin-part-{i}"), part, selected(plugin.defaults, i), move |n| links(n, |p, _| {
                                    let changed = &mut p.plugs.toggled;
                                    if changed.contains(&i) { changed.retain(|j| *j != i) } else { changed.push(i) }
                                }))
                            }}</div>
                        }
                        <div class="plug-acts">
                            <button id="plugin-add" class="act main" disabled={!(0..plugin.parts.len()).any(|i| selected(plugin.defaults, i))} on:click={press({
                                let (id, name, folder) = (plugin.id, plugin.name.clone(), unquoted(words).to_owned());
                                let chosen: Vec<_> = (0..plugin.parts.len()).filter(|&i| selected(plugin.defaults, i)).collect();
                                move |n| links(n, |p, d| {
                                    p.plugs.words.clear();
                                    p.plugs.toggled.clear();
                                    p.plugs.came = true;
                                    p.plugs.plugin = Some(name.clone());
                                    d.added = None;
                                    d.ask_server(AskServer::Install { folder: folder.clone(), id, selected: chosen.clone() });
                                })
                            })}>"Add selected"</button>
                            <button class="act bare" id="plugin-cancel" on:click={press(|n| typed(n, ""))}>"Cancel"</button>
                        </div>
                    </div>
                }
            }
            if skills::finds(d, page) { <div>{|doc: &mut Document, at| skills::found(doc, at, d, page)}</div> }
            if over.is_some() || !words.is_empty() { <div>{|doc: &mut Document, at| most(doc, at, nova, page, over)}</div> }
        </div>
    );
    doc.sync_input_value(field, FieldIdentity::Stable, &plugs.words);
    node
}

/// Those that fit what is typed, else those that most people use.
pub fn most(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, over: Option<ThingId>) -> NodeId {
    let words = page.plugs.words.trim();
    let id = if over.is_some() { plus::FIELD } else { FIELD };
    ui!(retain doc, at =>
        <div class="plug-most" role="group" aria-label="Services">
            for (i, it) in free(&nova.desk, words).into_iter().take(MOST).enumerate(), key = it.key {
                <button id={format!("{id}-{}", it.key)} class="plug-one" class:on={i == 0 && !words.is_empty()}
                    on:click={press(move |n| if let Some(thing) = over { plus::one(n, thing, it) } else { one(n, it) })}>
                    <i:{mark(it)}/><span class="fades">{it.name}</span>
                </button>
            }
        </div>
    )
}

/// From somewhere else: the page, where its row says how far it is.
pub fn go(nova: &mut Nova, it: &'static Service) {
    open(nova, List::Connected);
    one(nova, it);
}

pub fn one(nova: &mut Nova, it: &'static Service) {
    if it.no().is_some() {
        // The line under the field says why.
        return links(nova, |page, _| page.plugs.words = it.name.into());
    }
    links(nova, |page, _| page.plugs.words.clear());
    connect(nova, it);
}
