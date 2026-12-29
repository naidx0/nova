//! The services that people use most, by the names they know them under. Only who lets a program in today without a deal
//! with its maker can be connected (`docs/proof/raw/connections`); the others say what stands in the way.

use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{LazyLock, PoisonError, RwLock},
};

use crate::{Desk, HERE};
use Way::{At, GitHub, Mailbox, No};
use nova_model::{
    Body, Routine, RoutineId, Server, ServerId, ThingId, What, Who,
    servers::{
        Login, Reach, SLACK_APP, Works,
        catalog::{Auth, Entry, FEATURED, REGISTRY, endpoint_key},
    },
};
use uuid::Uuid;

/// How one gets there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    /// Its own address. Where it wants to know who comes, the person says so in the browser.
    At(&'static str),
    /// An address and a password that is made for it.
    Mailbox,
    /// Through the program `gh` that the person signs in to.
    GitHub,
    /// Not today, and why. `{}` is its name.
    No(&'static str),
}

#[derive(PartialEq, Eq, Debug)]
pub struct Service {
    pub key: &'static str,
    pub name: &'static str,
    /// What it is for, in a few words.
    pub what: &'static str,
    pub way: Way,
    /// Where its own pages are.
    site: &'static str,
    pub entry: Option<&'static Entry>,
}

impl Service {
    fn from_entry(entry: &'static Entry) -> Self {
        let way = match entry.auth {
            Auth::Github => GitHub,
            Auth::Mailbox => Mailbox,
            Auth::Unavailable => No(entry.reason.as_deref().unwrap_or("Unavailable")),
            Auth::Slack if SLACK_APP.is_empty() => No("{} has not approved Nova yet"),
            Auth::Oauth | Auth::None | Auth::Slack | Auth::Header | Auth::Bearer => At(&entry.url),
        };
        Self { key: &entry.id, name: &entry.name, what: &entry.description, way, site: &entry.site, entry: Some(entry) }
    }
}

static ALL: LazyLock<Vec<Service>> = LazyLock::new(|| FEATURED.iter().map(Service::from_entry).collect());

// A saved row keeps its own visible name. Only the main entry is offered by a bare service name.
static ALTERNATES: LazyLock<HashMap<&str, Service>> = LazyLock::new(|| {
    let mut rows = HashMap::new();
    for it in ALL.iter() {
        if let Some(entry) = it.entry {
            for (url, name) in &entry.alternates {
                rows.insert(url.as_str(), Service { name, way: At(url), ..*it });
            }
        }
    }
    rows
});

/// Index display names and addresses once. Nothing is fetched while typing.
struct Listing {
    service: Service,
    name: String,
    about: String,
}

static LISTED: LazyLock<Vec<Listing>> = LazyLock::new(|| {
    REGISTRY
        .iter()
        .map(|entry| Listing {
            service: Service::from_entry(entry),
            name: entry.name.to_lowercase(),
            about: entry.description.to_lowercase(),
        })
        .collect()
});

static NAMES: LazyLock<HashMap<&str, &Service>> = LazyLock::new(|| {
    LISTED.iter().flat_map(|row| [(row.service.key, &row.service), (row.name.as_str(), &row.service)]).collect()
});

static URLS: LazyLock<HashMap<&str, &Service>> = LazyLock::new(|| {
    LISTED
        .iter()
        .filter_map(|row| {
            let At(url) = row.service.way else { return None };
            Some((url.trim_end_matches('/'), &row.service))
        })
        .collect()
});

/// Custom endpoints met in a talk.
static MORE: RwLock<Vec<&'static Service>> = RwLock::new(vec![]);

thread_local! {
    // The walk or test installs its own services on the thread that runs its window.
    static STAND_INS: RefCell<Vec<&'static Service>> = const { RefCell::new(Vec::new()) };
}

fn keep(it: Service) -> &'static Service {
    let it: &'static Service = Box::leak(Box::new(it));
    MORE.write().unwrap_or_else(PoisonError::into_inner).push(it);
    it
}

fn kept(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// A made-up service on this computer. With the name of one of ours it stands in its place, so that nobody is asked who is
/// not made up.
pub fn pretend(name: &str, url: &str) -> &'static Service {
    let key = kept(name.to_lowercase());
    let way = At(kept(url.into()));
    let it = match ALL.iter().find(|it| it.key == key).or_else(|| NAMES.get(key).copied()) {
        Some(old) => Service { way, ..*old },
        None => Service { key, name: kept(name.into()), what: "Fruit", way, site: "fruit.invalid", entry: None },
    };
    let it: &'static Service = Box::leak(Box::new(it));
    STAND_INS.with_borrow_mut(|all| all.push(it));
    it
}

pub fn all() -> impl Iterator<Item = &'static Service> {
    let mut others = MORE.read().unwrap_or_else(PoisonError::into_inner).clone();
    STAND_INS.with_borrow(|all| others.extend(all.iter().copied().filter(|it| it.entry.is_none())));
    ALL.iter().map(in_place).chain(others)
}

/// A link that only agents use, from somebody who is on no list: by its place or by its end. What it is called is where it
/// leads, because nobody of ours looked at it.
fn met(url: &str) -> Option<&'static Service> {
    let (place, way) = (host(url)?.to_lowercase(), url.split(['?', '#']).next()?.trim_end_matches('/'));
    let here = ["localhost", "127.0.0.1"].contains(&place.split(':').next()?);
    let safe = url.starts_with("https://") || here && url.starts_with("http://");
    // While it is typed its place still grows: only the end says that it is all there.
    if !safe || !way.ends_with("/mcp") || !place.contains(['.', ':']) || scoped_endpoint(&place).is_some() {
        return None;
    }
    let there = |it: &&Service| matches!(it.way, At(own) if own == url);
    let old = MORE.read().unwrap_or_else(PoisonError::into_inner).iter().copied().find(there);
    let made = || {
        let place = kept(place.strip_prefix("mcp.").unwrap_or(&place).to_owned());
        // Preferences remember the endpoint without saving its path or query.
        let key = kept(Uuid::new_v5(&Uuid::NAMESPACE_URL, url.as_bytes()).to_string());
        keep(Service { key, name: place, what: "", way: At(kept(url.into())), site: "one.invalid", entry: None })
    };
    Some(old.unwrap_or_else(made))
}

/// The place that an address leads to.
pub(crate) fn host(url: &str) -> Option<&str> {
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = if scheme == "https" { host.strip_suffix(":443").unwrap_or(host) } else { host };
    (!host.is_empty() && !host.contains(['@', '\\'])).then_some(host)
}

/// This place, or one that belongs to it.
fn of(host: &str, site: &str) -> bool {
    host.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

impl Service {
    /// Nobody of ours looked at it: it came with a link.
    pub fn is_met(&self) -> bool {
        self.what.is_empty()
    }

    /// A name on its own always means the default server, even if another region is already connected.
    pub fn is(&self, it: &Server) -> bool {
        let (At(own), Reach::Address(url)) = (self.way, &it.reach) else { return false };
        if self.entry.is_some_and(|entry| !entry.alternates.is_empty()) {
            return own == url || endpoint_key(url).as_deref() == Some(own);
        }
        self.takes(url)
    }

    /// This link is the one that agents use.
    pub fn takes(&self, url: &str) -> bool {
        let At(own) = self.way else { return false };
        own == url
            || self.entry.is_some_and(|entry| {
                if entry.url == own {
                    entry.endpoint(url)
                } else {
                    entry.alternates.contains_key(own) && endpoint_key(url).as_deref() == Some(own)
                }
            })
    }

    /// Show the same destination before the press as in the saved row.
    pub fn for_address(&'static self, url: &str) -> &'static Service {
        endpoint_key(url).and_then(|base| ALTERNATES.get(base.as_ref())).filter(|it| it.key == self.key).unwrap_or(self)
    }

    /// Keep an explicit region, earlier address or project. Queries and fragments never travel with it.
    pub fn scope(&self, url: &str) -> Option<String> {
        let entry = self.entry?;
        if !self.takes(url) {
            return None;
        }
        let base = endpoint_key(url)?;
        let project = entry.inbox.as_ref().is_some_and(|feed| feed.scoped) && base != entry.url.trim_end_matches('/');
        (project || !entry.alternates.is_empty()).then(|| base.into_owned())
    }

    pub fn matches(&self, it: &Server, scope: Option<&str>) -> bool {
        let Reach::Address(url) = &it.reach else { return false };
        match scope {
            Some(at) => self.takes(url) && endpoint_key(url).as_deref() == Some(at),
            None => self.is(it),
        }
    }

    fn preference(&self, scope: Option<&str>) -> String {
        scope.map_or_else(|| self.key.to_owned(), |url| Uuid::new_v5(&Uuid::NAMESPACE_URL, url.as_bytes()).to_string())
    }

    pub fn listed(&self) -> bool {
        self.entry.is_some_and(|entry| entry.site.is_empty())
    }

    /// Show where a key or a sign-in will go, never a path or a query from a pasted link.
    pub fn address(&self) -> Option<&str> {
        let At(url) = self.way else { return None };
        host(url)
    }

    pub fn description(&self) -> String {
        format!("{}  {}", self.address().unwrap_or(self.name), self.what)
    }

    /// Why it cannot be connected today, as a whole sentence.
    pub fn no(&self) -> Option<String> {
        if let No(why) = self.way { Some(why.replace("{}", self.name)) } else { None }
    }
}

/// What a server is known as.
pub fn known(it: &Server) -> Option<&'static Service> {
    let Reach::Address(url) = &it.reach else { return None };
    if let Some(it) = endpoint_key(url).and_then(|base| ALTERNATES.get(base.as_ref())) {
        return Some(it);
    }
    all().find(|one| !one.is_met() && one.is(it)).or_else(|| listed_at(url))
}

pub fn by_key(key: &str) -> Option<&'static Service> {
    all().find(|one| one.key == key).or_else(|| NAMES.get(key).copied().filter(|it| it.key == key).map(in_place))
}

/// Only the exact label or ID can turn a name found in another program into a suggestion.
pub fn exact(name: &str) -> Option<&'static Service> {
    let name = name.to_lowercase();
    all()
        .find(|it| it.entry.is_some() && (it.key == name || it.name.to_lowercase() == name))
        .or_else(|| NAMES.get(name.as_str()).copied().map(in_place))
}

fn in_place(service: &'static Service) -> &'static Service {
    STAND_INS.with_borrow(|all| {
        all.iter().rev().find(|it| it.entry.is_some() && it.key == service.key).copied().unwrap_or(service)
    })
}

fn listed_at(url: &str) -> Option<&'static Service> {
    endpoint_key(url)
        .and_then(|base| URLS.get(base.as_ref()).copied())
        .or_else(|| STAND_INS.with_borrow(|all| all.iter().rev().copied().find(|it| it.listed() && it.takes(url))))
}

/// Those that put something into the Inbox.
fn fills() -> impl Iterator<Item = &'static str> {
    ["gmail", "github", "slack"].into_iter().chain(nova_model::SERVICES.iter().copied().filter(|id| *id != "slack"))
}

impl Desk {
    /// What fills the Inbox: each service, and whether it is connected.
    pub fn fills(&self) -> impl Iterator<Item = (&'static Service, bool)> {
        fills().filter_map(|key| {
            let it = by_key(key).filter(|it| !matches!(it.way, No(_)))?;
            let there = match it.way {
                Mailbox => self.servers().iter().any(|it| it.reach.mailbox().is_some() && it.mail == Some(true)),
                GitHub => self.taste.github,
                _ => self.servers().iter().any(|server| it.is(server)),
            };
            Some((it, there))
        })
    }
}

/// Never replace a project or region in an unrecognized link with the general service.
fn scoped_endpoint(place: &str) -> Option<&'static Service> {
    ALL.iter().find(|it| {
        it.entry.is_some_and(|entry| {
            (entry.inbox.as_ref().is_some_and(|inbox| inbox.scoped) || !entry.alternates.is_empty())
                && (it.address() == Some(place) || entry.alternates.keys().any(|url| host(url) == Some(place)))
        })
    })
}

/// Whose link this is: one that agents use, or one of its own pages.
pub fn by_link(url: &str) -> Option<&'static Service> {
    let host = host(url)?.to_ascii_lowercase();
    if let Some(service) = scoped_endpoint(&host) {
        return service.takes(url).then_some(service);
    }
    let path = url.split(['?', '#']).next()?.trim_end_matches('/');
    let explicit = host.split('.').any(|part| part == "mcp") || path.ends_with("/mcp") || path.ends_with("/http");
    listed_at(url).or_else(|| {
        all().find(|one| {
            if explicit || one.is_met() {
                return one.takes(url);
            }
            of(&host, one.site) || matches!(one.way, At(own) if self::host(own) == Some(&host))
        })
    })
}

/// Those that fit what was typed, best first: a word of the name that begins so, then what it is for. Without words those
/// that can be connected.
pub fn find(words: &str) -> Vec<&'static Service> {
    let words = words.trim().to_lowercase();
    if words.is_empty() {
        return all().filter(|it| !it.is_met() && !matches!(it.way, No(_))).collect();
    }
    if let Some(it) = exact(&words) {
        return vec![it];
    }
    let begins = |text: &str| text.starts_with(&words) || text.split(' ').any(|word| word.starts_with(&words));
    let (mut names, rest): (Vec<_>, Vec<_>) =
        all().filter(|it| !it.is_met()).partition(|it| begins(&it.name.to_lowercase()) || it.key.starts_with(&words));
    if names.is_empty() || words.chars().count() > 3 {
        names.extend(
            LISTED
                .iter()
                .filter(|row| begins(&row.name) || row.service.key.starts_with(&words))
                .map(|row| in_place(&row.service)),
        );
    }
    names.extend(rest.into_iter().filter(|it| begins(&it.what.to_lowercase())));
    if names.is_empty() {
        names.extend(
            LISTED
                .iter()
                .filter(|row| begins(&row.about) || row.service.address().is_some_and(|host| host.starts_with(&words)))
                .map(|row| in_place(&row.service)),
        );
    }
    names
}

/// A service that would help in this talk and is not there.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Lacks {
    pub service: &'static Service,
    /// Only this project or server can satisfy a request for a particular address.
    pub scope: Option<String>,
    /// It was connected before and wants the person back.
    pub server: Option<ServerId>,
    /// What for, in a few words.
    pub why: String,
    /// It is about what stands in the box and was not sent.
    pub typed: bool,
}

/// Links to a service in what somebody wrote.
fn link(text: &str) -> Option<(&'static Service, &str)> {
    let links = text.split(|c: char| c.is_whitespace() || "()<>[]\"'".contains(c));
    links.filter(|it| it.starts_with("http")).find_map(|url| Some((by_link(url).or_else(|| met(url))?, url)))
}

#[cfg(test)]
fn linked(text: &str) -> Option<&'static Service> {
    Some(link(text)?.0)
}

/// Somebody says that they want a service, and nothing else: "I want Linear", "connect my Notion".
fn wanted(text: &str) -> Option<&'static Service> {
    const WISH: [&str; 7] = ["want", "need", "connect", "add", "use", "link", "open"];
    const MORE: [&str; 11] = ["i", "we", "to", "my", "our", "the", "with", "please", "nova", "a", "and"];
    let text = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    // The name ends it, or a word that only asks nicely.
    let text = text.strip_suffix(" please").unwrap_or(&text);
    // Common words are also registry names. Only offer these on a direct request.
    if let Some(name) = text.strip_prefix("connect ").or_else(|| text.strip_prefix("please connect ")) {
        let name = name.trim_start();
        if let Some(it) = NAMES.get(name).or_else(|| NAMES.get(name.strip_prefix("my ")?)) {
            return Some(in_place(it));
        }
    }
    let rest = |it: &Service| text.strip_suffix(&it.name.to_lowercase())?.strip_suffix(' ').map(str::to_owned);
    all().filter(|it| !it.is_met()).find(|it| {
        rest(it).is_some_and(|rest| {
            let mut words = rest.split_whitespace();
            words.clone().any(|word| WISH.contains(&word))
                && words.all(|word| WISH.contains(&word) || MORE.contains(&word))
        })
    })
}

/// The service that somebody asks for with these words, by a link or by a wish.
pub(crate) fn request(text: &str) -> Option<(&'static Service, Option<String>, bool)> {
    if let Some((service, url)) = link(text) {
        Some((service, service.scope(url), true))
    } else {
        Some((wanted(text)?, None, false))
    }
}

#[cfg(test)]
fn asked(text: &str) -> Option<&'static Service> {
    Some(request(text)?.0)
}

/// What an agent looked for names a service.
fn named(words: &str) -> Option<&'static Service> {
    let words = words.to_lowercase();
    let whole = |name: &str| {
        let mut all = words.match_indices(name);
        let part = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        all.any(|(at, _)| !part(words[..at].chars().next_back()) && !part(words[at + name.len()..].chars().next()))
    };
    all().find(|it| whole(&it.name.to_lowercase()))
}

/// The same in what a routine does. A name that is a word of every day counts only as its maker writes it.
fn meant(words: &str) -> Option<&'static Service> {
    const EVERY_DAY: [&str; 9] = ["Box", "Intercom", "Linear", "Neon", "Notion", "Sentry", "Square", "Stripe", "Canva"];
    let one = |name: &str| words.split(|c: char| !c.is_alphanumeric()).any(|it| it == name);
    // Whoever writes "monday" means the day.
    named(words).filter(|it| it.key != "monday" && (!EVERY_DAY.contains(&it.name) || one(it.name)))
}

impl Desk {
    /// Only what somebody really asked for in this turn: a link or the wish that the person wrote, or what its agent looked for and did
    /// not find. Nothing is guessed from other words.
    pub fn lacks(&self, thing: ThingId) -> Option<Lacks> {
        // What is connected here is used by who works here, and never by a guest.
        let of = self.host_of(thing.0).or_else(|| self.project_of(thing).and_then(|it| self.host_of(it.0)));
        let here = self.own_computers().iter().find(|(_, it)| it.road == Some(HERE)).map(|(h, _)| *h);
        if self.room(thing).is_some() || of.is_some_and(|h| Some(h) != here) {
            return None;
        }
        let why = |it: &Service| {
            if it.is_met() { "The link leads to tools for agents" } else { "To open the link you wrote" }
        };
        let asks = |text: &str, draft: bool| {
            let (it, scope, linked) = request(text)?;
            let says = if linked {
                why(it).to_owned()
            } else if it.listed() {
                // A registry name in an earlier message cannot ask to continue the chat.
                if !draft {
                    return None;
                }
                it.description()
            } else {
                it.what.to_owned()
            };
            Some((it, scope, says))
        };
        let typed = asks(self.paper(thing).text, true);
        let is_typed = typed.is_some();
        let (service, scope, why) = typed.or_else(|| {
            let mut looked = None;
            for item in self.chat(thing)?.newest() {
                match &item.body {
                    Body::Did(it) if it.what == What::Lacked && looked.is_none() => {
                        looked = named(&it.name).map(|one| (one, None, format!("It looked for \"{}\"", it.name)));
                    }
                    Body::Said(said) if said.by == Who::Me => {
                        let sent = asks(&said.text, false);
                        // A tool search gives the service name, but only the person's link gives the destination.
                        if let (Some((one, _, _)), Some((at, Some(_), _))) = (&looked, &sent)
                            && one.key == at.key
                        {
                            return sent;
                        }
                        return looked.or(sent);
                    }
                    _ => {}
                }
            }
            looked
        })?;
        let service = scope.as_deref().map_or(service, |url| service.for_address(url));
        let not_now = (self.project_of(thing), service.preference(scope.as_deref()));
        if self.taste.not_now.contains(&not_now) {
            return None;
        }
        let server = self.is_missing(service, scope.as_deref())?;
        Some(Lacks { service, scope, server, why, typed: is_typed })
    }

    /// What this routine needs and what is not connected where Nova works.
    pub fn routine_lacks(&self, it: &Routine) -> Option<&'static Service> {
        let here = self.own_computers().iter().find(|(_, it)| it.road == Some(HERE)).map(|(h, _)| *h);
        let service = meant(&format!("{} {}", it.what, it.name)).filter(|_| here.is_some())?;
        // Its own pages in the browser are another way there.
        let without = it.what.to_lowercase().contains("browser")
            || self.taste.not_now.contains(&(it.project, service.key.to_owned()));
        (!without && self.host_of(it.id.0) == here).then(|| self.is_missing(service, None))?.map(|_| service)
    }

    /// It can be connected and is not. Gives the one that was connected before and wants the person back.
    fn is_missing(&self, service: &Service, scope: Option<&str>) -> Option<Option<ServerId>> {
        let mail = service.way == Mailbox;
        if !(mail || matches!(service.way, At(_))) {
            return None;
        }
        // One on a computer that is away helps nobody now.
        let there =
            |it: &&Server| (service.matches(it, scope) || mail && it.reach.mailbox().is_some()) && self.is_there(it);
        let mut expired = None;
        for it in self.servers().into_iter().filter(there) {
            let works = !it.login.is_some_and(Login::asks) && matches!(it.works, Works::Yes | Works::Trying);
            // A second account may already work. A deliberate switch-off also needs no prompt.
            if mail || works || !it.on || it.login == Some(Login::Waiting) {
                return None;
            }
            expired.get_or_insert(it.id);
        }
        Some(expired)
    }

    /// It gets there otherwise, so that is not said again.
    pub fn routine_without(&mut self, id: RoutineId, service: &Service) {
        let Some(project) = self.routine(id).map(|it| it.project) else { return };
        self.taste.not_now.insert((project, service.key.into()));
        self.stale = true;
        self.show(crate::Show::Control);
    }

    /// Not in this project any more. It can be connected all the same.
    pub fn not_now(&mut self, thing: ThingId, service: &Service) {
        let project = self.project_of(thing);
        let scope = self.lacks(thing).filter(|it| it.service == service).and_then(|it| it.scope);
        self.taste.not_now.insert((project, service.preference(scope.as_deref())));
        self.stale = true;
        self.show(crate::Show::Box(thing));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stand_in_belongs_to_its_own_test_window_thread() {
        for id in ["api-ninjas", "linear"] {
            let own = by_key(id).unwrap();
            let url = "http://127.0.0.1:9/mcp";
            std::thread::spawn(move || {
                let local = pretend(id, url);
                assert_eq!(local.way, Way::At(url));
                assert_eq!(by_key(id), Some(local));
                assert_eq!(exact(own.name), Some(local));
                assert_eq!(by_link(url), Some(local));
            })
            .join()
            .unwrap();
            assert_eq!(by_key(id), Some(own));
            assert_eq!(exact(own.name), Some(own));
        }
    }

    #[test]
    fn every_registry_service_can_be_found_by_its_exact_name_and_id() {
        let source = include_str!("../../../tools/registry/contracts-v1.tsv");
        let mut count = 0;
        for row in source.lines().skip(1) {
            let fields: Vec<_> = row.split('\t').collect();
            let (url, id, name) = (fields[2], fields[5], fields[6]);
            let it = by_key(id).unwrap_or_else(|| panic!("missing {id}"));
            assert_eq!(it.name, name);
            assert!(it.takes(url));
            for query in [name, id] {
                let found = find(query);
                assert_eq!(found.first(), Some(&it), "{query}");
                assert_eq!(found.iter().filter(|s| s.key == id).count(), 1);
            }
            count += 1;
        }
        assert!(count >= 300);
    }

    #[test]
    fn connect_by_exact_name_or_id_in_a_message_reaches_the_whole_registry() {
        for entry in REGISTRY.iter() {
            for text in [format!("Connect {}", entry.name), format!("Please connect {}!", entry.id)] {
                assert_eq!(
                    request(&text).map(|(it, scope, link)| (it.key, scope, link)),
                    Some((entry.id.as_str(), None, false)),
                    "{text}"
                );
            }
        }
        assert_eq!(wanted("Connect my GitLab please").unwrap().key, "gitlab");
        for text in [
            "GitLab",
            "connect GitLa",
            "Do not connect GitLab",
            "Connect GitLab outside this project",
            "Why connect GitLab",
            "I use GitLab",
            "I want the list to be like GitLab",
            "Connect a service that is not listed",
        ] {
            assert_eq!(request(text), None, "{text}");
        }
    }

    #[test]
    fn the_registry_matches_the_service_only_at_its_own_endpoint() {
        let it = by_key("microsoft-learn").expect("a server from the registry");
        assert_eq!(it.name, "Microsoft Learn");
        let url = "https://learn.microsoft.com/api/mcp";
        assert_eq!(by_link(url), Some(it));
        for other in [
            "http://learn.microsoft.com/api/mcp",
            "https://learn.microsoft.com/en-us/",
            "https://learn.microsoft.com/other/mcp",
            "https://learn.microsoft.com@elsewhere.invalid/api/mcp",
        ] {
            assert!(!it.takes(other));
            assert_ne!(by_link(other), Some(it));
        }
        assert!(all().all(|entry| entry.key != it.key), "no registry advertising on an empty field");
        assert_eq!(wanted("Add Microsoft Learn"), None, "no guesses about prose");
    }

    #[test]
    fn a_named_connection_uses_the_current_address_but_explicit_ones_keep_their_region_or_original_path() {
        for (key, current, other) in [
            ("netlify", "https://mcp.netlify.com/mcp", "https://netlify-mcp.netlify.app/mcp"),
            ("cloudflare", "https://mcp.cloudflare.com/mcp", "https://bindings.mcp.cloudflare.com/mcp"),
            ("paypal", "https://mcp.paypal.com/http", "https://mcp.paypal.com/mcp"),
            ("intercom", "https://mcp.intercom.com/mcp", "https://mcp.eu.intercom.com/mcp"),
            ("webflow", "https://mcp.webflow.com/mcp", "https://mcp.eu.webflow.com/mcp"),
        ] {
            let it = by_key(key).unwrap();
            assert_eq!(it.way, Way::At(current));
            for url in [current, other] {
                assert!(it.takes(url), "{url}");
                assert_eq!(by_link(url), Some(it), "{url}");
                let link = format!("{url}/?from=docs#start");
                assert_eq!(request(&link), Some((it, Some(url.to_owned()), true)), "{url}");
                let wrong = format!("{url}/other");
                assert!(!it.takes(&wrong));
                assert!(by_link(&wrong).is_none(), "do not fall back to another server for {wrong}");
            }
            assert_eq!(request(&format!("Connect {}", it.name)), Some((it, None, false)));
        }
    }

    #[test]
    fn an_alternate_is_known_by_its_own_name_and_never_answers_for_the_default() {
        let saved = |url: &str| -> Server {
            serde_json::from_value(serde_json::json!({
                "id": ServerId::new(), "rev": 1, "name": "custom", "reach": {"address": url},
                "on": true, "works": "yes", "made": 0
            }))
            .unwrap()
        };
        for (key, url, label) in [
            ("intercom", "https://mcp.eu.intercom.com/mcp", "Intercom EU"),
            ("webflow", "https://mcp.eu.webflow.com/mcp", "Webflow EU"),
            ("cloudflare", "https://bindings.mcp.cloudflare.com/mcp", "Cloudflare Workers Bindings"),
            ("paypal", "https://mcp.paypal.com/mcp", "PayPal (earlier address)"),
            ("netlify", "https://netlify-mcp.netlify.app/mcp", "Netlify (earlier address)"),
        ] {
            let it = by_key(key).unwrap();
            let Way::At(primary) = it.way else { panic!() };
            let current = saved(primary);
            let other = saved(&format!("{url}/?from=docs"));
            assert!(it.is(&current) && it.matches(&current, None));
            assert!(!it.is(&other) && !it.matches(&other, None), "{key}");
            assert!(!it.matches(&current, Some(url)) && it.matches(&other, Some(url)));
            let named = known(&other).expect("a published alternate");
            assert_eq!((named.name, named.key, named.way), (label, key, Way::At(url)));
            assert!(named.is(&other) && !named.is(&current));
        }
    }

    #[test]
    fn an_unknown_mcp_address_cannot_turn_into_a_different_published_endpoint() {
        for url in [
            "https://binding.mcp.cloudflare.com/mcp",
            "https://mcp.eu2.intercom.com/mcp",
            "https://mcp.eu2.webflow.com/mcp",
            "https://sandbox.paypal.com/mcp",
            "https://other.linear.app/mcp",
        ] {
            let service = asked(url).unwrap();
            assert!(service.is_met(), "{url}");
            assert_eq!(service.way, Way::At(url));
            assert_eq!(by_link(url), Some(service));
        }
        assert!(by_link("https://mcpp.paypal.com/http").is_none());
        assert!(asked("https://mcpp.paypal.com/http").is_none());
        assert_eq!(asked("https://linear.app/acme/issues"), by_key("linear"));
    }

    #[test]
    fn a_project_link_with_the_default_port_keeps_the_project() {
        for service in all().filter(|it| it.entry.is_some_and(|e| e.inbox.as_ref().is_some_and(|r| r.scoped))) {
            let Way::At(base) = service.way else { panic!() };
            let host = host(base).unwrap();
            let port = base.replacen(host, &format!("{}:443", host.to_ascii_uppercase()), 1);
            let url = format!("{port}/alpha/store/?view=all#item");
            let (it, scope, _) = request(&url).expect("a link to this project");
            assert_eq!(it.key, service.key);
            assert_eq!(scope.as_deref(), Some(format!("{base}/alpha/store").as_str()));
        }
    }

    #[test]
    fn an_unrecognized_project_path_never_offers_the_whole_service() {
        for service in all().filter(|it| it.entry.is_some_and(|e| e.inbox.as_ref().is_some_and(|r| r.scoped))) {
            let Way::At(base) = service.way else { panic!() };
            for path in ["alpha//store", "alpha/../store", "alpha/%2Fstore", "alpha/./store", "alpha/../mcp"] {
                let link = format!("{base}/{path}");
                assert!(request(&link).is_none(), "{link}");
            }
            assert_eq!(request(base).map(|(it, scope, _)| (it.key, scope)), Some((service.key, None)));
        }
        assert_eq!(asked("https://vercel.com/acme/store").unwrap().key, "vercel");
        assert_eq!(asked("https://app.sentry.io/issues/12").unwrap().key, "sentry");
    }

    #[test]
    fn a_conversation_never_offers_a_link_with_an_account_in_the_address() {
        for link in ["https://person@mcp.linear.app/mcp", "https://person@other.invalid/mcp"] {
            assert!(request(link).is_none(), "{link}");
        }
        assert!(asked("https://other.invalid/mcp").is_some());
    }

    #[test]
    fn a_link_to_a_second_server_on_one_host_keeps_its_own_address() {
        let a = "https://mcp.example.invalid/team-a/mcp";
        let b = "https://mcp.example.invalid/team-b/mcp";
        let first = asked(a).unwrap();
        let second = asked(b).unwrap();
        assert!(first.takes(a) && !first.takes(b));
        assert!(second.takes(b) && !second.takes(a));
        assert_ne!(first.key, second.key);
        assert_eq!(by_key(second.key), Some(second));
        assert_eq!(asked(a), Some(first));
        assert_eq!(asked(b), Some(second));
        assert!(asked("https://mcp.example.invalid/home").is_none());
    }

    #[test]
    fn a_page_fragment_cannot_change_the_kind_of_key_the_service_needs() {
        for entry in nova_model::servers::catalog::REGISTRY.iter() {
            let ours = by_key(&entry.id).unwrap();
            for end in ["#docs", "/#docs", "?view=app#docs"] {
                let url = format!("{}{end}", entry.url.trim_end_matches('/'));
                assert!(ours.takes(&url), "{url}");
                assert_eq!(by_link(&url), Some(ours), "{url}");
                assert_eq!(asked(&url), Some(ours), "{url}");
            }
        }
    }

    #[test]
    fn a_service_is_found_by_its_name_by_what_it_is_for_and_by_a_link() {
        let names = |words| find(words).iter().map(|it| it.name).collect::<Vec<_>>();
        assert_eq!(names("lin"), ["Linear"]);
        assert_eq!(names("Hugging f"), ["Hugging Face"]);
        assert_eq!(names("tick"), ["Linear", "Jira"]);
        assert_eq!(names("zzz"), [""; 0]);
        assert_eq!((names("meet"), names("wispr")), (vec!["Granola", "Wispr Flow"], vec!["Wispr Flow"]));
        let link = |url| by_link(url).map(|it| it.name);
        assert_eq!(link("https://linear.app/acme/issue/PAY-12"), Some("Linear"));
        assert_eq!(link("https://mcp.linear.app/mcp"), Some("Linear"));
        assert_eq!(link("https://notes.granola.ai/d/one"), Some("Granola"));
        assert_eq!(link("https://api.wisprflow.ai/connect/mcp"), Some("Wispr Flow"));
        assert_eq!(link("https://team.slack.com/archives/C1"), Some("Slack"));
        assert_eq!(link("https://notlinear.app/mcp"), None, "another place that ends the same");
        assert_eq!(link("https://linear.app.example.net/"), None);
    }

    #[test]
    fn only_a_link_or_the_whole_name_is_taken_for_a_service() {
        let link = |text| linked(text).map(|it| it.name);
        assert_eq!(link("Look at (https://linear.app/acme/issue/PAY-12), please"), Some("Linear"));
        assert_eq!(link("A linear growth, see linear.app"), None);
        // Nobody of ours knows them: they are called by where they lead, and only a whole link for agents counts.
        assert_eq!(link("Use https://mcp.example.com/mcp here"), Some("example.com"));
        assert_eq!(link("http://localhost:3000/mcp"), Some("localhost:3000"));
        assert_eq!(link("https://linear.app.example.com/mcp"), Some("linear.app.example.com"));
        assert_eq!((link("https://mcp.example.org"), link("https://example.org/docs/mcp/start")), (None, None));
        assert_eq!(link("http://mcp.example.org/mcp"), None, "nobody signs in where others can read it");
        assert!(find("").iter().chain(&find("exam")).all(|it| !it.is_met()), "none of them is recommended");
        let wish = |text| wanted(text).map(|it| it.name);
        assert_eq!((wish("I want Linear"), wish("connect my Notion please")), (Some("Linear"), Some("Notion")));
        assert_eq!((wish("Add Hugging Face."), wish("Linear")), (Some("Hugging Face"), None));
        for text in [
            "I want linear growth",
            "I want the list to be like Linear",
            "Do not use Linear",
            "Why use Linear",
            "relinear",
        ] {
            assert_eq!(wish(text), None, "{text}");
        }
        let does = |text| meant(text).map(|it| it.name);
        assert_eq!((does("Check my gmail for what is new"), does("Sum up Linear")), (Some("Gmail"), Some("Linear")));
        for text in ["Say what came in since Monday", "Draw a linear growth", "Look into the box", "What is new"] {
            assert_eq!(does(text), None, "{text}");
        }
        let name = |text| named(text).map(|it| it.name);
        assert_eq!(name("linear ticket PAY-12"), Some("Linear"));
        assert_eq!(name("Hugging Face models"), Some("Hugging Face"));
        assert_eq!((name("nonlinear fit"), name("a ticket")), (None, None));
    }

    /// Without words only what can really be connected is offered, and who cannot says why.
    #[test]
    fn who_does_not_let_a_program_in_is_only_found_by_name() {
        assert!(find("").iter().all(|it| it.no().is_none()));
        assert_eq!(find("asana")[0].no().unwrap(), "Asana has not approved Nova yet");
        assert_eq!(find("google cal")[0].no().unwrap(), "Google has not approved Nova yet");
        assert_eq!(find("jira")[0].no().unwrap(), "Jira has no sign-in for Nova yet");
        // Our client speaks only the way in one address, not the old one in two.
        assert!(!ALL.iter().any(|it| matches!(it.way, At(url) if url.ends_with("/sse"))));
        // Each that is offered was asked, and let a program in: see the file.
        let asked = include_str!("../tests/fixtures/connection-status.txt").to_lowercase();
        for it in ALL.iter() {
            let line = asked.lines().find(|line| line.starts_with(it.key)).map(str::to_owned);
            match it.way {
                At(_) => {
                    assert!(line.is_some_and(|line| line.contains(" good") || line.contains(" open")), "{}", it.name)
                }
                No(_) => assert!(!line.is_some_and(|line| line.contains(" good")), "{}", it.name),
                Mailbox | GitHub => {}
            }
        }
    }
}
