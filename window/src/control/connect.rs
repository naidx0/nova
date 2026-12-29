//! What one wants connected, said in one field: a name, a link, an address for mail or a whole setup text. Below it stand
//! the services that most people use. From the press on, everything goes by itself up to the row with its tick, and only
//! the "Allow" of the service is the person's.

use nova_desk::adds::Step;
use nova_desk::connected::{Does, Row};
use nova_desk::services::{self, Service, Way};
use nova_desk::{Added, Desk, HERE, known};
use nova_host::Looked;
use nova_model::servers::{AskServer, DoServer, Login, May, Reach, Works, is_address};
use nova_model::{Server, ServerId, ThingId};
use stencil_ui::input::FieldIdentity;
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::{List, Mine, Page, change, connected, open, plus, skills};
use crate::first;
use crate::float::{Ask, Yes};
use crate::nova::Nova;
use crate::pages::{allow, makes};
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

struct InTalk {
    thing: ThingId,
    service: &'static Service,
    scope: Option<String>,
    typed: bool,
    server: Option<ServerId>,
}

impl InTalk {
    fn matches(&self, it: &Server) -> bool {
        self.server.is_none_or(|id| it.id == id) && self.service.matches(it, self.scope.as_deref())
    }

    fn server<'a>(&self, d: &'a Desk) -> Option<&'a Server> {
        match self.server {
            Some(id) => d.server(id).filter(|it| self.matches(it)),
            None => d.servers().into_iter().find(|it| self.matches(it)),
        }
    }
}

#[derive(Default)]
pub struct Plugs {
    /// What is typed. There may be a key in it, so it goes with the page and is kept nowhere.
    pub words: String,
    /// What stood there when it was sent off. Who types on meanwhile keeps that.
    sent: String,
    toggled: Vec<usize>,
    wants: Vec<(ServerId, Far)>,
    just: Vec<(ServerId, f64)>,
    /// Pressed in a talk: which one, for what service, and whether nobody there waits for it.
    by: Vec<InTalk>,
    /// The person is at these in their other browser, and Nova comes to the front when they are done there.
    outside: Vec<ServerId>,
    /// Asked in the middle, and the person said yes: it waits there for how it ends.
    yes: Option<(For, Yes)>,
    /// The popup in which something is written.
    pub asked: Option<u64>,
    names: Option<Vec<crate::server_names::ServerName>>,
    more_names: bool,
    needs_link: bool,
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
            services::by_link(words).map(|it| it.for_address(words)).map(Self::Service).or_else(|| {
                (!place.is_empty()).then(|| Self::Place(place.rsplit('@').next().unwrap_or_default().to_owned()))
            })
        } else if is_setup(words) {
            Some(Self::Setup)
        } else {
            free(d, words).first().copied().map(Self::Service)
        }
    }

    /// What the button says. Without one there is nothing to press.
    fn press(&self) -> Option<String> {
        Some(match self {
            Self::Service(it) if it.no().is_some() => return None,
            Self::Service(it) => format!("Connect {}", it.name),
            Self::Place(place) => format!("Connect {place}"),
            Self::Plugin => "Preview plugin".into(),
            Self::Skills => "Look for skills".into(),
            Self::Mail => "Connect this mailbox".into(),
            Self::Setup => "Look at it".into(),
        })
    }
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
fn free(d: &Desk, words: &str) -> Vec<&'static Service> {
    let servers = d.servers();
    let free = |it: &&Service| match it.way {
        Way::GitHub => !words.is_empty() && !connected::github(d),
        _ => !servers.iter().any(|server| it.is(server)),
    };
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

impl Plugs {
    /// The page is gone, and with it what was typed. What is on its way goes on.
    pub fn leave(&mut self) -> Self {
        let Self { wants, just, by, outside, yes, asked, .. } = std::mem::take(self);
        Self { wants, just, by, outside, yes, asked, ..Self::default() }
    }

    /// They are there, and the person wants them to work.
    pub fn came(&mut self, ids: &[ServerId]) {
        if self.words == self.sent {
            self.words.clear();
        }
        self.wants.extend(ids.iter().map(|id| (*id, Far::New)));
    }

    pub fn is_just(&self, id: ServerId) -> bool {
        self.just.iter().any(|(it, _)| *it == id)
    }

    /// It is new here, so its row comes.
    pub fn is_new(&self, id: ServerId) -> bool {
        self.is_just(id) || self.wants.iter().any(|(it, _)| *it == id)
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
        self.just.iter().any(|(_, until)| clock >= *until)
            || self.wants.iter().any(|(id, far)| Self::next(d, *id, *far).is_some())
    }

    /// Gives whether somebody came back from the browser and it works, and the talks that waited for one that is there now.
    fn turn(&mut self, d: &mut Desk, clock: f64) -> (bool, Vec<(ThingId, &'static Service)>) {
        self.just.retain(|(_, until)| clock < *until);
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
                on.extend(
                    self.by
                        .iter()
                        .filter(|it| !it.typed && d.server(id).is_some_and(|at| it.matches(at)))
                        .map(|it| (it.thing, it.service)),
                );
            }
        }
        // Nobody waits any longer: it was said that it is there, or it did not come to that.
        let refused = matches!(d.added, Some(Added::No(_)));
        let (wants, just) = (&self.wants, &self.just);
        self.by.retain(|talk| {
            talk.server(d).map_or(!refused, |it| {
                wants.iter().any(|(id, _)| *id == it.id) || just.iter().any(|(id, _)| *id == it.id)
            })
        });
        (back, on)
    }

    fn by_of(&self, thing: ThingId) -> Option<&InTalk> {
        self.by.iter().find(|it| it.thing == thing)
    }
}

/// Before each picture, whatever is in front. Gives when it has to be looked at again though nothing happens.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    while let Some((id, visit)) = nova.desk.take_visit() {
        // The page of the service is next, so nothing stands in front of it. Its row says the rest.
        if let Some((_, yes)) = take_yes(nova) {
            yes.leaves(nova);
        }
        goes(nova, id, visit.0);
    }
    let clock = nova.clock;
    let due = {
        let page = nova.see::<Mine>().0.borrow();
        page.connected.adds.due(&nova.desk) || page.plugs.due(&nova.desk, clock)
    };
    if due {
        let talks = !nova.see::<Mine>().0.borrow().plugs.by.is_empty();
        let (back, on) = change(nova, |page, d| page.plugs.turn(d, clock));
        if back {
            nova.system(|host| host.activate_app());
        }
        if talks && let Some(Added::No(why)) = nova.desk.added.clone() {
            nova.tell(why);
        }
        for (thing, service) in on {
            // One that still works finds it by itself.
            if nova.desk.thing(thing).is_some() && !nova.desk.running().contains(&thing) {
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
    nova.see::<Mine>().0.borrow().plugs.just.iter().map(|(_, until)| *until).reduce(f64::min)
}

fn take_yes(nova: &Nova) -> Option<(For, Yes)> {
    nova.see::<Mine>().0.borrow_mut().plugs.yes.take()
}

/// How it ended with the one that the person said yes to. Nothing: it is on its way.
fn yes_ends(nova: &Nova) -> Option<Result<(), String>> {
    let page = nova.see::<Mine>().0.borrow();
    let For::Service(service) = page.plugs.yes.as_ref()?.0 else { return added(&nova.desk, &page) };
    let Some(it) = server_of(&nova.desk, service) else {
        let Some(Added::No(why)) = &nova.desk.added else { return None };
        return Some(Err(why.clone()));
    };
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
    change(nova, |page, d| {
        page.plugs.wants.retain(|(it, _)| *it != id);
        page.plugs.by.retain(|talk| !d.server(id).is_some_and(|it| talk.matches(it)));
        d.shuts_allow(id);
    });
}

pub fn outside(nova: &mut Nova, id: ServerId, url: String) {
    let failed = move |n: &mut Nova| {
        n.act(|d| d.do_server(DoServer::SignOut { id }));
        n.tell("No browser opened. Try again");
    };
    if url.starts_with("https://") || url.starts_with("http://127.0.0.1:") {
        change(nova, |page, _| page.plugs.outside.push(id));
        nova.browse(url, failed)
    } else {
        failed(nova)
    }
}

pub fn sign_in(nova: &mut Nova, id: ServerId) {
    change(nova, |page, d| {
        page.plugs.wants.retain(|(it, _)| *it != id);
        page.plugs.wants.push((id, Far::Asked));
        d.sign_in(id, HERE);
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
    let Some(offer) = nova.desk.lacks(thing).filter(|it| it.service == service) else { return };
    chosen_in(nova, thing, service, Some(offer));
}

/// A choice from the plus is independent of any link being typed into the draft.
pub(super) fn chosen_in(nova: &mut Nova, thing: ThingId, service: &'static Service, there: Option<services::Lacks>) {
    let server = there.as_ref().and_then(|it| it.server);
    let retry = server.map(|id| trouble(nova, id).2);
    if let Some(does @ (Does::Key(id) | Does::Here(id))) = &retry {
        return connected::act(nova, Row::Server(*id), does);
    }
    if service.way == Way::Mailbox || server.is_none() && Step::key_for(service).is_some() {
        return connect(nova, service);
    }
    let typed = there.as_ref().is_none_or(|it| it.typed);
    let scope = there.as_ref().and_then(|it| it.scope.as_deref());
    change(nova, |page, d| {
        d.added = None;
        page.plugs.by.retain(|it| it.thing != thing);
        page.plugs.by.push(InTalk { thing, service, typed, server, scope: scope.map(str::to_owned) });
    });
    match server {
        Some(id) if matches!(retry, Some(Does::SignIn(_))) => sign_in(nova, id),
        Some(id) => change(nova, |page, d| {
            page.plugs.wants.retain(|(it, _)| *it != id);
            page.plugs.wants.push((id, Far::New));
            d.do_server(DoServer::Try { id });
        }),
        // The press there was the yes.
        None => start_at(nova, service, scope),
    }
    nova.focus_box();
}

pub fn cancel_in(nova: &mut Nova, thing: ThingId) {
    let server = nova.see::<Mine>().0.borrow().plugs.by_of(thing).and_then(|it| it.server(&nova.desk)).map(|it| it.id);
    change(nova, |page, d| {
        page.plugs.by.retain(|it| it.thing != thing);
        if let Some(id) = server {
            let asked = page.plugs.wants.contains(&(id, Far::Asked));
            page.plugs.wants.retain(|(it, _)| *it != id);
            // A retry can be using a saved sign-in. Only stop a browser sign-in in progress.
            let login = d.server(id).and_then(|it| it.login);
            if login == Some(Login::Waiting) || asked && login.is_some_and(Login::asks) {
                d.do_server(DoServer::SignOut { id });
            }
        }
    });
    nova.focus_box();
}

/// What was pressed in this talk, how far it is, and one line about that.
pub fn how(nova: &Nova, thing: ThingId) -> Option<(&'static Service, How, String)> {
    let page = nova.see::<Mine>().0.borrow();
    let talk = page.plugs.by_of(thing)?;
    let (service, typed) = (talk.service, talk.typed);
    let (how, says) = match talk.server(&nova.desk) {
        Some(it) if page.plugs.is_just(it.id) => {
            let says = match it.usable() {
                0 if !it.tools.is_empty() => "Allow changes in Connections".into(),
                1 => "1 tool.".into(),
                many => format!("{many} tools."),
            };
            (How::There, if typed || it.usable() == 0 { says } else { format!("{says} It goes on where it was.") })
        }
        Some(it) if it.login == Some(Login::Waiting) => {
            (How::Waits, nova_desk::connected::allows(&nova.desk, it).into())
        }
        _ => (How::Waits, "Asking it".into()),
    };
    Some((service, how, says))
}

/// What went wrong with it the last time. That one has to sign in says the button.
pub fn trouble(nova: &Nova, id: ServerId) -> (Option<String>, &'static str, Does) {
    let page = nova.see::<Mine>().0.borrow();
    let row = page.connected.stands(&nova.desk, Row::Server(id));
    let (button, does) = match row.does {
        Some(it @ (_, Does::Key(_) | Does::SignIn(_) | Does::Here(_))) => it,
        _ => ("Try again", Does::Look),
    };
    (Some(row.about).filter(|it| it != "Not signed in"), button, does)
}

/// Isolated profiles never read the computer's home folder. Only names cross from the reader to the window.
pub(super) fn discover(nova: &mut Nova) {
    if nova.see::<Mine>().0.borrow().plugs.names.is_some() {
        return;
    }
    let home = if cfg!(test) {
        nova.data.join("home")
    } else {
        if nova.pretend
            || cfg!(any(debug_assertions, feature = "harness"))
            || std::env::args_os().any(|arg| arg == "--data")
        {
            return;
        }
        let Some(home) = std::env::home_dir() else { return };
        home
    };
    change(nova, |page, _| page.plugs.names = Some(Vec::new()));
    let post = nova.post();
    std::thread::spawn(move || {
        let names = crate::server_names::discover(&home);
        post.send(move |n: &mut Nova| {
            if connected::in_front(n) {
                change(n, |page, _| page.plugs.names = Some(names));
            }
        });
    });
}

pub(super) type Suggestion<'a> = (usize, &'a crate::server_names::ServerName, Option<&'static Service>);

fn visible<'a>(page: &Page, all: &'a [Suggestion<'a>]) -> &'a [Suggestion<'a>] {
    if page.plugs.more_names { all } else { &all[..all.len().min(MOST)] }
}

// A name in another app can suggest a known endpoint, never another kind of sign-in.
fn offered(name: &str) -> Option<&'static Service> {
    services::exact(name).filter(|it| matches!(it.way, Way::At(_)))
}

fn choose_found(nova: &mut Nova, name: &str) {
    if let Some(it) = offered(name) {
        return one(nova, it);
    }
    typed(nova, "");
    change(nova, |page, _| page.plugs.needs_link = true);
    nova.focus_on(FIELD, None);
}

pub(super) fn suggestions<'a>(d: &Desk, page: &'a Page) -> Vec<Suggestion<'a>> {
    let Some(names) = &page.plugs.names else { return vec![] };
    if !page.plugs.words.trim().is_empty() || names.is_empty() {
        return vec![];
    }
    let servers = d.servers();
    names
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let offered = offered(&item.name);
            let already =
                servers.iter().any(|it| offered.map_or_else(|| it.name.eq_ignore_ascii_case(&item.name), |s| s.is(it)));
            if already {
                return None;
            }
            Some((i, item, offered))
        })
        .collect()
}

pub(super) fn found(doc: &mut Document, at: NodeId, page: &Page, all: &[Suggestion<'_>]) -> NodeId {
    let shown = visible(page, all);
    ui!(retain doc, at =>
        <div>
            if !all.is_empty(){
                <h2 class="head plug-head">"From other apps"</h2>
                <div class="plug-most found-list" role="group" aria-label="From other apps">
                    for (i,item,service) in shown.iter().copied(), key = i {
                        <button id={format!("found-{i}")} class="plug-one plug-found" aria-label={format!("{} from {}",item.name,item.source)}
                            on:click={press({let name=item.name.clone();move |n| choose_found(n,&name)})}>
                            <i:{service.map_or(Icon::Plug,mark)}/>
                            <span class="plug-what"><b class="fades">{&item.name}</b><span class="fades">{item.source}</span></span>
                        </button>
                    }
                </div>
                if all.len()>shown.len() {
                    <button class="act bare" on:click={press(|n|change(n,|page,_|page.plugs.more_names=true))}>{format!("Show all {}",all.len())}</button>
                }
            }
        </div>
    )
}

/// The page with the keyboard in its field, from wherever one is.
pub fn begin(nova: &mut Nova) {
    open(nova, List::Connected);
    nova.focus_on(FIELD, None);
}

pub fn typed(nova: &mut Nova, text: &str) {
    change(nova, |page, d| {
        page.skills.look = None;
        page.plugs.toggled.clear();
        page.plugs.words = text.into();
        page.plugs.needs_link = false;
        // What was wrong before was about other words.
        page.connected.adds.go(d, Step::No);
    });
}

/// The same service on this computer, too: the one it is on is away, or somebody has to sign in there.
pub fn here(nova: &mut Nova, id: ServerId) {
    let Some(it) = nova.desk.server(id) else { return };
    match (services::known(it), &it.reach) {
        (Some(service), Reach::Address(url)) => connect_at(nova, service, service.scope(url)),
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
    let words = nova.see::<Mine>().0.borrow().plugs.words.trim().to_owned();
    let mut offer = Offer::of(&nova.desk, &words);
    if matches!(offer, Some(Offer::Plugin)) && is_setup(&words) && !std::path::Path::new(unquoted(&words)).is_dir() {
        offer = Some(Offer::Setup);
    }
    match offer {
        // The button already names the service. A scoped link still goes to its own address.
        Some(Offer::Service(it)) if it.takes(&words) && Step::key_for(it).is_none() => {
            plug(nova, it.scope(&words).as_deref().unwrap_or(&words))
        }
        Some(Offer::Service(it)) => starts(nova, it),
        Some(Offer::Plugin) => change(nova, |p, d| {
            p.plugs.toggled.clear();
            d.ask_server(AskServer::Preview { folder: unquoted(&words).to_owned() });
        }),
        Some(Offer::Skills) => skills::look(nova, &words),
        Some(Offer::Place(_)) => plug(nova, &words),
        Some(Offer::Mail) => {
            change(nova, |page, d| {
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
            Err(why) => change(nova, |_, d| d.added = Some(Added::No(why))),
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
        line: "Starts a program on this computer".into(),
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
        return yes.ends(nova, Err("Another one is being added. Try again".into()));
    }
    change(nova, |page, d| (page.plugs.yes, d.added) = (Some((what, yes)), None));
    sends(nova);
}

fn plug(nova: &mut Nova, text: &str) {
    change(nova, |page, d| {
        if page.connected.adds.plug(d, text) {
            page.plugs.sent = page.plugs.words.clone();
        }
    });
}

/// One press on its name: one question, with what Nova gets there.
pub fn connect(nova: &mut Nova, it: &'static Service) {
    connect_at(nova, it, None)
}

fn connect_at(nova: &mut Nova, it: &'static Service, scope: Option<String>) {
    if !matches!(it.way, Way::At(_)) || Step::key_for(it).is_some() {
        return starts(nova, it);
    }
    let mut what = it.what.chars();
    let line = if it.listed() {
        it.description()
    } else if let Some(first) = what.next() {
        format!("Reads {}{}", first.to_lowercase(), what.as_str())
    } else {
        it.address().unwrap_or(it.name).to_owned()
    };
    nova.yes_or_no(Ask {
        sign: mark(it),
        title: format!("Connect {}?", it.name),
        line,
        yes: "Connect",
        does: Box::new(move |n, yes| {
            let what = if scope.is_some() { For::Pasted } else { For::Service(it) };
            waits(n, what, yes, |n| start_at(n, it, scope.as_deref()))
        }),
        ..Ask::default()
    });
}

/// The person said yes to it.
fn starts(nova: &mut Nova, it: &'static Service) {
    start_at(nova, it, None)
}

fn start_at(nova: &mut Nova, it: &'static Service, scope: Option<&str>) {
    if let Some(step) = Step::key_for(it) {
        change(nova, |page, _| page.plugs.sent = page.plugs.words.clone());
        return connected::show(nova, step);
    }
    match it.way {
        Way::At(url) => {
            // Who only came with a link has no name of its own.
            plug(nova, &if it.is_met() { url.to_owned() } else { named(it.key, scope.unwrap_or(url)) });
        }
        // Google says who one is when one signs in there. The address is asked for once a password is there.
        Way::Mailbox => makes::begin(nova, None),
        // It has a row from now on, which says how far it is and has the next press.
        Way::GitHub => {
            let does = change(nova, |page, d| {
                page.connected.github = true;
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
        return page.plugs.needs_link.then(|| ("Paste its link or command".into(), false));
    }
    if page.skills.look.is_some() {
        return skills::says(d, page);
    }
    match offer {
        Some(Offer::Service(it)) if let Some(why) = it.no() => Some((why, false)),
        Some(Offer::Service(it)) if it.listed() => Some((it.description(), false)),
        None => Some(match services::find(words).first() {
            Some(it) => (format!("{} is connected already.", it.name), false),
            None => ("Unknown. Paste its link or command".into(), false),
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
    let node = ui!(retain doc, at =>
        <div class="plug-top">
            <div class="plug-field">
                <i:search/>
                <input ref={&mut field} id={id} autocomplete="off" placeholder="Search, or paste a link" title="Or a skill link, or plugin and its name" aria-label="What to connect"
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
                                super::row::switch(doc, at, &format!("plugin-part-{i}"), part, selected(plugin.defaults, i), move |n| change(n, |p, _| {
                                    let changed = &mut p.plugs.toggled;
                                    if changed.contains(&i) { changed.retain(|j| *j != i) } else { changed.push(i) }
                                }))
                            }}</div>
                        }
                        <div class="plug-acts">
                            <button id="plugin-add" class="act main" disabled={!(0..plugin.parts.len()).any(|i| selected(plugin.defaults, i))} on:click={press({
                                let (id, folder) = (plugin.id, unquoted(words).to_owned());
                                let chosen: Vec<_> = (0..plugin.parts.len()).filter(|&i| selected(plugin.defaults, i)).collect();
                                move |n| change(n, |p, d| {
                                    p.plugs.words.clear();
                                    p.plugs.toggled.clear();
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
            if over.is_some() || !words.is_empty() { <div>{|doc: &mut Document, at| most(doc, at, nova, page, over, &[])}</div> }
        </div>
    );
    doc.sync_input_value(field, FieldIdentity::Stable, &plugs.words);
    node
}

/// Those that fit what is typed, else those that most people use.
pub(super) fn most(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    page: &Page,
    over: Option<ThingId>,
    names: &[Suggestion<'_>],
) -> NodeId {
    let words = page.plugs.words.trim();
    let shown = visible(page, names)
        .iter()
        .filter_map(|(_, _, service)| service.map(|it| it.key))
        .collect::<std::collections::HashSet<_>>();
    let id = if over.is_some() { plus::FIELD } else { FIELD };
    ui!(retain doc, at =>
        <div class="plug-most" role="group" aria-label="Services">
            for (i, it) in free(&nova.desk, words).into_iter().filter(|it| !shown.contains(it.key)).take(MOST).enumerate(), key = it.key {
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
        return change(nova, |page, _| page.plugs.words = it.name.into());
    }
    change(nova, |page, _| page.plugs.words.clear());
    connect(nova, it);
}
