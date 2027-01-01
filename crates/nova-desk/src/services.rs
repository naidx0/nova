//! The services that people use most, by the names they know them under. Only who lets a program in today without a deal
//! with its maker can be connected (`docs/proof/raw/connections`); the others say what stands in the way.

use std::sync::{PoisonError, RwLock};

use crate::{Desk, HERE};
use Way::{At, GitHub, Mailbox, No};
use nova_model::brain::{Feed, Kind};
use nova_model::{
    Body, Routine, RoutineId, Server, ServerId, ThingId, What, Who,
    servers::{Login, Reach, SLACK, SLACK_APP, SLACK_OWN, Works},
};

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
}

const DEAL: &str = "{} has not approved Nova yet";
const CHECK: &str = "Google has not approved Nova yet";
const SILENT: &str = "{} has no sign-in for Nova yet";

const fn it(key: &'static str, name: &'static str, what: &'static str, way: Way, site: &'static str) -> Service {
    Service { key, name, what, way, site }
}

/// Those that most people use first. Who cannot be connected comes last and is only found by its name.
const ALL: &[Service] = &[
    it("linear", "Linear", "Tickets and projects", At("https://mcp.linear.app/mcp"), "linear.app"),
    it("notion", "Notion", "Pages and notes", At("https://mcp.notion.com/mcp"), "notion.so"),
    it("gmail", "Gmail", "Mail", Mailbox, "mail.google.com"),
    it("github", "GitHub", "Code and reviews", GitHub, "github.com"),
    it("granola", "Granola", "Notes of your meetings", At("https://mcp.granola.ai/mcp"), "granola.ai"),
    it("wispr", "Wispr Flow", "Notes of your meetings", At("https://api.wisprflow.ai/connect/mcp"), "wisprflow.ai"),
    it(
        "slack",
        "Slack",
        "Messages",
        if SLACK_APP.is_empty() && !SLACK_OWN { No(DEAL) } else { At(SLACK) },
        "slack.com",
    ),
    it("figma", "Figma", "Designs", At("https://mcp.figma.com/mcp"), "figma.com"),
    it("stripe", "Stripe", "Payments", At("https://mcp.stripe.com"), "stripe.com"),
    it("sentry", "Sentry", "Errors in your programs", At("https://mcp.sentry.dev/mcp"), "sentry.io"),
    it("vercel", "Vercel", "Sites and builds", At("https://mcp.vercel.com"), "vercel.com"),
    it("supabase", "Supabase", "Databases", At("https://mcp.supabase.com/mcp"), "supabase.com"),
    it("canva", "Canva", "Pictures and slides", At("https://mcp.canva.com/mcp"), "canva.com"),
    it("huggingface", "Hugging Face", "Models and data", At("https://huggingface.co/mcp"), "huggingface.co"),
    it("airtable", "Airtable", "Tables", At("https://mcp.airtable.com/mcp"), "airtable.com"),
    it(
        "cloudflare",
        "Cloudflare",
        "Sites and domains",
        At("https://bindings.mcp.cloudflare.com/mcp"),
        "cloudflare.com",
    ),
    it("paypal", "PayPal", "Payments", At("https://mcp.paypal.com/mcp"), "paypal.com"),
    it("intercom", "Intercom", "Customer chats", At("https://mcp.intercom.com/mcp"), "intercom.com"),
    it("netlify", "Netlify", "Sites and builds", At("https://netlify-mcp.netlify.app/mcp"), "netlify.com"),
    it("posthog", "PostHog", "How a product is used", At("https://mcp.posthog.com/mcp"), "posthog.com"),
    it("clickup", "ClickUp", "Tasks and projects", At("https://mcp.clickup.com/mcp"), "clickup.com"),
    it("monday", "monday", "Tasks and projects", At("https://mcp.monday.com/mcp"), "monday.com"),
    it("neon", "Neon", "Databases", At("https://mcp.neon.tech/mcp"), "neon.tech"),
    it("webflow", "Webflow", "Sites", At("https://mcp.webflow.com/mcp"), "webflow.com"),
    it("square", "Square", "Payments and shops", At("https://mcp.squareup.com/mcp"), "squareup.com"),
    it("zapier", "Zapier", "Many services through one", At("https://mcp.zapier.com/api/v1/connect"), "zapier.com"),
    it("context7", "Context7", "Docs of libraries", At("https://mcp.context7.com/mcp"), "context7.com"),
    it("deepwiki", "DeepWiki", "What a repository does", At("https://mcp.deepwiki.com/mcp"), "deepwiki.com"),
    it("atlassian", "Jira", "Tickets and pages", No(SILENT), "atlassian.net"),
    it("asana", "Asana", "Tasks and projects", No(DEAL), "asana.com"),
    it("hubspot", "HubSpot", "Customers", No(DEAL), "hubspot.com"),
    it("box", "Box", "Files", No(DEAL), "box.com"),
    it("google-calendar", "Google Calendar", "Calendar", No(CHECK), "calendar.google.com"),
];

/// What one looks for a service by, in this order.
pub const KINDS: [&str; 5] = ["Work", "Email and meetings", "Design", "Code", "Business"];

/// Those that no list of ours names: they came with a link, one for each place, or are made up for a test or a walk.
static MORE: RwLock<Vec<&'static Service>> = RwLock::new(vec![]);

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
    let (name, what, site) = match ALL.iter().find(|it| it.key == key) {
        Some(it) => (it.name, it.what, it.site),
        None => (kept(name.into()), "Fruit", "fruit.invalid"),
    };
    keep(it(key, name, what, At(kept(url.into())), site))
}

#[cfg(test)]
thread_local! {
    /// How many services were gone through.
    static LOOKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub fn all() -> impl Iterator<Item = &'static Service> {
    let more = MORE.read().unwrap_or_else(PoisonError::into_inner).clone();
    let place = |it: &'static Service| {
        #[cfg(test)]
        LOOKS.set(LOOKS.get() + 1);
        more.iter().find(|one| one.key == it.key).copied().unwrap_or(it)
    };
    let ours: Vec<_> = ALL.iter().map(place).collect();
    let others: Vec<_> = more.iter().copied().filter(|it| ALL.iter().all(|one| one.key != it.key)).collect();
    ours.into_iter().chain(others)
}

/// A link that only agents use, from somebody who is on no list: by its place or by its end. What it is called is where it
/// leads, because nobody of ours looked at it.
fn met(url: &str) -> Option<&'static Service> {
    let (place, way) = (host(url)?.to_lowercase(), url.split(['?', '#']).next()?.trim_end_matches('/'));
    let here = ["localhost", "127.0.0.1"].contains(&place.split(':').next()?);
    let safe = url.starts_with("https://") || here && url.starts_with("http://");
    // While it is typed its place still grows: only the end says that it is all there.
    if !safe || !way.ends_with("/mcp") || !place.contains(['.', ':']) {
        return None;
    }
    let there = |it: &&Service| matches!(it.way, At(own) if own == url);
    let old = MORE.read().unwrap_or_else(PoisonError::into_inner).iter().copied().find(there);
    let made = || {
        let place = kept(place.strip_prefix("mcp.").unwrap_or(&place).to_owned());
        keep(it(place, place, "", At(kept(url.into())), "one.invalid"))
    };
    Some(old.unwrap_or_else(made))
}

/// The place that an address leads to.
fn host(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?;
    host.rsplit('@').next().filter(|it| !it.is_empty())
}

/// This place, or one that belongs to it.
fn of(host: &str, site: &str) -> bool {
    host.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

impl Service {
    /// Under which of `KINDS` it stands. None is one that no list of ours names.
    pub fn kind(&self) -> Option<&'static str> {
        let at = match self.key {
            "linear" | "notion" | "airtable" | "clickup" | "monday" | "zapier" | "atlassian" | "asana" | "box"
            | "google-calendar" => 0,
            "gmail" | "slack" | "granola" | "wispr" => 1,
            "figma" | "canva" | "webflow" => 2,
            "github" | "sentry" | "vercel" | "supabase" | "huggingface" | "cloudflare" | "netlify" | "neon"
            | "context7" | "deepwiki" => 3,
            "stripe" | "paypal" | "intercom" | "posthog" | "square" | "hubspot" => 4,
            _ => return None,
        };
        Some(KINDS[at])
    }

    /// This page is one of its own.
    pub fn has_page(&self, address: &str) -> bool {
        host(address).is_some_and(|it| of(it, self.site))
    }

    /// Where its own pages are.
    pub fn site(&self) -> &'static str {
        self.site
    }

    /// What one gets by it, for whoever is there often and has it not connected. Without an answer it is not offered.
    pub fn gets(&self) -> Option<String> {
        let what = match self.key {
            "linear" => "your tickets",
            "notion" => "your pages",
            "github" => "your code and its reviews",
            "granola" | "wispr" => "the notes of your meetings",
            "slack" => "your messages",
            "figma" | "canva" => "your designs",
            "stripe" | "paypal" | "square" => "your payments",
            "sentry" => "the errors of your programs",
            "vercel" | "netlify" => "your builds",
            "supabase" | "neon" => "your databases",
            "huggingface" => "models and data",
            "airtable" => "your tables",
            "cloudflare" => "your domains",
            "intercom" => "your customer chats",
            "posthog" => "how your product is used",
            "clickup" | "monday" => "your tasks",
            "webflow" => "your sites",
            _ => return None,
        };
        self.no().is_none().then(|| format!("Agents could read {what}"))
    }

    /// Nobody of ours looked at it: it came with a link.
    pub fn is_met(&self) -> bool {
        self.what.is_empty()
    }

    /// This server is the one behind it.
    pub fn is(&self, it: &Server) -> bool {
        let Reach::Address(url) = &it.reach else { return false };
        self.takes(url)
    }

    /// This link is the one that agents use.
    pub fn takes(&self, url: &str) -> bool {
        matches!(self.way, At(own) if host(url) == host(own))
    }

    /// Why it cannot be connected today, as a whole sentence.
    pub fn no(&self) -> Option<String> {
        if let No(why) = self.way { Some(why.replace("{}", self.name)) } else { None }
    }
}

/// What a server is known as.
pub fn known(it: &Server) -> Option<&'static Service> {
    all().find(|one| !one.is_met() && one.is(it))
}

pub fn by_key(key: &str) -> Option<&'static Service> {
    all().find(|one| one.key == key)
}

/// Those that put something into the Inbox.
const FILLS: [&str; 7] = ["gmail", "github", "slack", "linear", "notion", "sentry", "vercel"];

impl Desk {
    /// What fills the Inbox: each service, and whether it is connected.
    pub fn fills(&self) -> impl Iterator<Item = (&'static Service, bool)> {
        // Once for all of them: the window asks in each of its turns.
        let (all, servers) = (all().collect::<Vec<_>>(), self.servers());
        FILLS.iter().filter_map(move |key| {
            let it = all.iter().copied().find(|one| one.key == *key).filter(|it| !matches!(it.way, No(_)))?;
            let there = match it.way {
                Mailbox => servers.iter().any(|it| it.mail == Some(true)),
                GitHub => self.taste.github,
                _ => servers.iter().any(|server| it.is(server)),
            };
            // What came in tells it, too: it can be connected on another computer that is away now.
            let came = |feed: &Feed| match it.way {
                Mailbox => feed.kind == Kind::Mail && feed.key != nova_model::MAIL,
                _ => feed.key == it.key,
            };
            Some((it, there || self.came().feeds().iter().any(came)))
        })
    }
}

/// Whose link this is: one that agents use, or one of its own pages.
pub fn by_link(url: &str) -> Option<&'static Service> {
    let host = host(url)?.to_lowercase();
    all().find(|one| of(&host, one.site) || matches!(one.way, At(own) if self::host(own) == Some(&host)))
}

/// Those that fit what was typed, best first: a word of the name that begins so, then what it is for. Without words those
/// that can be connected.
pub fn find(words: &str) -> Vec<&'static Service> {
    let words = words.trim().to_lowercase();
    if words.is_empty() {
        return all().filter(|it| !it.is_met() && !matches!(it.way, No(_))).collect();
    }
    let begins = |text: &str| {
        let text = text.to_lowercase();
        text.starts_with(&words) || text.split(' ').any(|word| word.starts_with(&words))
    };
    let (names, rest): (Vec<_>, Vec<_>) =
        all().filter(|it| !it.is_met()).partition(|it| begins(it.name) || it.key.starts_with(&words));
    names.into_iter().chain(rest.into_iter().filter(|it| begins(it.what))).collect()
}

/// A service that would help in this talk and is not there.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Lacks {
    pub service: &'static Service,
    /// It was connected before and wants the person back.
    pub server: Option<ServerId>,
    /// What for, in a few words.
    pub why: String,
    /// It is about what stands in the box and was not sent.
    pub typed: bool,
}

/// Links to a service in what somebody wrote.
fn linked(text: &str) -> Option<&'static Service> {
    let links = text.split(|c: char| c.is_whitespace() || "()<>[]\"'".contains(c));
    links.filter(|it| it.starts_with("http")).find_map(|it| by_link(it).or_else(|| met(it)))
}

/// Somebody says that they want a service, and nothing else: "I want Linear", "connect my Notion".
fn wanted(text: &str) -> Option<&'static Service> {
    const WISH: [&str; 7] = ["want", "need", "connect", "add", "use", "link", "open"];
    const MORE: [&str; 11] = ["i", "we", "to", "my", "our", "the", "with", "please", "nova", "a", "and"];
    let text = text.trim().trim_end_matches(['.', '!']).to_lowercase();
    // The name ends it, or a word that only asks nicely.
    let text = text.strip_suffix(" please").unwrap_or(&text);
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
pub(crate) fn asked(text: &str) -> Option<&'static Service> {
    linked(text).or_else(|| wanted(text))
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
        if self.company(thing).is_some() || of.is_some_and(|h| Some(h) != here) {
            return None;
        }
        let why = |it: &Service| {
            if it.is_met() { "The link leads to tools for agents" } else { "To open the link you wrote" }
        };
        let asks = |text: &str| {
            let it = asked(text)?;
            Some((it, if linked(text).is_some() { why(it) } else { it.what }.to_owned()))
        };
        let typed = asks(self.paper(thing).text);
        let (is_typed, looked) = (typed.is_some(), |name| Some((named(name)?, format!("It looked for \"{name}\""))));
        let (service, why) = typed.or_else(|| {
            self.chat(thing)?.newest().find_map(|item| match &item.body {
                Body::Did(it) if it.what == What::Lacked => looked(&it.name).map(Some),
                Body::Said(said) if said.by == Who::Me => Some(asks(&said.text)),
                _ => None,
            })?
        })?;
        let not_now = (self.project_of(thing), service.key.to_owned());
        if self.taste.not_now.contains(&not_now) {
            return None;
        }
        Some(Lacks { service, server: self.is_missing(service)?, why, typed: is_typed })
    }

    /// What this routine needs and what is not connected where Nova works.
    pub fn routine_lacks(&self, it: &Routine) -> Option<&'static Service> {
        let here = self.own_computers().iter().find(|(_, it)| it.road == Some(HERE)).map(|(h, _)| *h);
        let service = meant(&format!("{} {}", it.what, it.name)).filter(|_| here.is_some())?;
        // Its own pages in the browser are another way there.
        let without = it.what.to_lowercase().contains("browser")
            || self.taste.not_now.contains(&(it.project, service.key.to_owned()));
        (!without && self.host_of(it.id.0) == here).then(|| self.is_missing(service))?.map(|_| service)
    }

    /// It can be connected and is not. Gives the one that was connected before and wants the person back.
    fn is_missing(&self, service: &Service) -> Option<Option<ServerId>> {
        let mail = service.way == Mailbox;
        if !(mail || matches!(service.way, At(_))) {
            return None;
        }
        // One on a computer that is away helps nobody now.
        let there = |it: &&Server| (service.is(it) || mail && it.reach.mailbox().is_some()) && self.is_there(it);
        let server = self.servers().into_iter().find(there);
        let good = |it: &Server| !it.login.is_some_and(Login::asks) && matches!(it.works, Works::Yes | Works::Trying);
        // Who switched it off or took it out of this project said so already.
        if server.is_some_and(|it| mail || good(it) || !it.on) {
            return None;
        }
        Some(server.map(|it| it.id))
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
        self.taste.not_now.insert((project, service.key.into()));
        self.stale = true;
        self.show(crate::Show::Box(thing));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_of_our_list_has_a_kind() {
        for it in ALL {
            assert!(it.kind().is_some(), "{}", it.name);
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

    /// The window asks for it in each of its turns, so twice for a letter that one types.
    #[test]
    fn what_fills_the_inbox_looks_at_few_services_and_sorts_all_connections_once() {
        let desk = Desk::open([], 1_000, [7; 16]);
        let from = (LOOKS.get(), crate::servers::SORTS.get());
        assert_eq!(desk.fills().count(), FILLS.len());
        let (looked, sorted) = (LOOKS.get() - from.0, crate::servers::SORTS.get() - from.1);
        assert!(looked < 2 * ALL.len(), "{looked} were looked at for {} of {}", FILLS.len(), ALL.len());
        assert_eq!(sorted, 1);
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
        for it in ALL {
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
