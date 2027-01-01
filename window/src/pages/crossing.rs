//! What another computer of the person has for this one, in one line with one press, and the question at the one that has it.
//! So far it is the saved passwords. This window makes a key for each request and opens with it what comes. The window over
//! there shows who asks and what goes, each with a tick, and after the yes and Windows Hello or Touch ID it seals that. The
//! engines in between carry one piece that they cannot read, see `passwords.rs` of `nova-host`.
//!
//! Only the engine of this very computer is listened to. Whoever has a window of theirs open on another computer can
//! neither see the question there nor answer it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::mem::take;

use nova_desk::{CAME, Computer, GAVE, HERE, Reach, works};
use nova_model::computer::Kind;
use nova_model::passwords::{AskPasswords, Gives, GotPasswords, PasswordsAsk, Wish};
use nova_model::{Get, Got, No, Up, site_of};
use nova_pages::{Asking, hello};
use uuid::Uuid;

use super::brings::{self, count, fitted};
use super::{set_up, signed};
use crate::control;
use crate::float::{Ask, Group, Pick, Picks, Yes};
use crate::nova::Nova;
use crate::start::Icon;

/// What is asked of the engine here has numbers from here on.
pub const MINE: u64 = 1 << 47;
const NOT_GIVEN: &str = concat!(hello!(), " did not open, so nothing went");
const OVER: &str = "That computer does not wait any more. Press there again";
/// So many stand there without a press.
const FEW: usize = 8;

/// What another computer has, and how far it is on its way here.
#[derive(Default)]
struct There {
    /// How many passwords. None: it did not say so far.
    many: Option<Result<u32, String>>,
    is: Is,
}

#[derive(Default)]
enum Is {
    #[default]
    Rests,
    /// The system asks here first, so that what comes can be sealed.
    Opens,
    /// It is asked there, under this number. The key is in here and nowhere else.
    Asks(Asking, u64),
    /// So many are new here, and so many had no room.
    Came(usize, usize),
    Wrong(String),
}

enum What {
    Count,
    Bring,
}

/// Another computer asks here, and nobody said yes or no so far.
struct Question {
    id: Uuid,
    wish: Wish,
    device: String,
    name: String,
    /// The site and who signs in there, as they stand in the question.
    all: Vec<(String, String)>,
    /// So many sites could not be read, and are not in it.
    unread: usize,
    /// The question in the window.
    asks: u64,
}

/// They are on their way to this computer, and the question in the window hears how it ends.
struct Went {
    device: String,
    /// So many did not open here.
    stay: usize,
    /// The line to the engine broke meanwhile, so they may have gone all the same.
    breaks: bool,
    yes: Yes,
}

#[derive(Default)]
pub struct Crossing {
    there: HashMap<String, There>,
    waits: HashMap<u64, (String, What)>,
    /// Counts what is asked.
    sent: u64,
    /// The computers that were asked how many they have since one looks at this.
    counted: HashSet<String>,
    /// The system has its question on the screen, for all that are at `Is::Opens`.
    opens: bool,
    question: Option<Question>,
    /// By the number under which the engine heard of it.
    went: HashMap<u64, Went>,
    /// The computers that got passwords from here, by their public id. No site and no name, and no number either: what went
    /// at one time is less than what such a computer has.
    gave: BTreeSet<String>,
    /// The computers whose passwords came here, and how many each had then. Only what it has more is offered again.
    came: BTreeMap<String, u32>,
}

impl Crossing {
    pub fn knows(&mut self, kept: &[(String, Vec<u8>)]) {
        let bytes = |of: &str| kept.iter().find(|(name, _)| name == of).map(|(_, bytes)| &bytes[..]);
        self.gave = bytes(GAVE).and_then(|it| serde_json::from_slice(it).ok()).unwrap_or_default();
        self.came = bytes(CAME).and_then(|it| serde_json::from_slice(it).ok()).unwrap_or_default();
    }
}

/// One computer that has something, as it stands in "Set up this computer" and on the first page after pairing.
pub struct Line {
    pub road: String,
    pub name: String,
    pub made: Kind,
    pub says: String,
    /// What the press does.
    pub next: Option<&'static str>,
    pub came: bool,
    /// It came at an earlier visit, and there is nothing new. Only whoever looks for it still has a line of it.
    pub old: bool,
    /// It said what it has. One that could not is no news where nobody asked for it.
    pub knows: bool,
}

/// All of them, also one that has nothing: there it says so. What else than passwords a computer has goes into the same
/// words, and `bring` begins it with the same press.
pub fn lines(nova: &Nova) -> Vec<Line> {
    let (d, its) = (&nova.desk, nova.see::<Crossing>());
    let one = |(at, it): (usize, Computer<'_>)| {
        let road = it.road.filter(|road| *road != HERE)?;
        let there = its.there.get(road);
        let begun = there.is_some_and(|it| !matches!(it.is, Is::Rests));
        // While its line is made anew what it has stays in sight.
        let known = it.reach == Reach::Coming && there.is_some_and(|it| it.many.is_some());
        if it.reach != Reach::Here && !begun && !known {
            return None;
        }
        let name = d.nick(at);
        let (says, next, came) = match there.map(|it| (&it.is, &it.many)) {
            Some((Is::Opens, _)) => (concat!(hello!(), " asks you first").into(), Some("Cancel"), false),
            Some((Is::Asks(..), _)) => (format!("Say yes on {name}"), Some("Cancel"), false),
            Some((Is::Came(0, 0), _)) => ("All passwords are here already".into(), None, true),
            Some((Is::Came(new, lost), _)) => (fitted(*new, *lost), None, true),
            Some((Is::Wrong(why), _) | (Is::Rests, Some(Err(why)))) => (why.clone(), Some("Try again"), false),
            Some((Is::Rests, Some(Ok(0)))) => ("No passwords are saved there".into(), None, false),
            Some((Is::Rests, Some(Ok(many)))) => match its.came.get(road) {
                Some(had) if many <= had => ("Passwords came over".into(), None, true),
                Some(had) => (count((many - had) as usize, "new passwords"), Some("Bring over"), false),
                None => (count(*many as usize, "passwords"), Some("Bring over"), false),
            },
            Some((Is::Rests, None)) | None => (String::new(), None, false),
        };
        let old = came && !begun;
        let knows = there.is_some_and(|it| matches!(it.many, Some(Ok(_))));
        Some(Line { road: road.into(), name, made: it.made, says, next, came, old, knows })
    };
    d.own_computers().into_iter().filter_map(one).collect()
}

fn asks(nova: &mut Nova, ask: AskPasswords) -> u64 {
    let its = nova.my::<Crossing>();
    its.sent += 1;
    let id = MINE + its.sent;
    nova.ask_road(HERE, Up::Get { id, get: Get::Passwords(ask) });
    id
}

/// The press on that line. While somebody is asked, here or there, the same press takes it back.
pub fn bring(nova: &mut Nova, road: &str) {
    let its = nova.my::<Crossing>();
    let there = its.there.entry(road.into()).or_default();
    match take(&mut there.is) {
        // The question of the system stays on the screen, and what is said to it begins nothing here.
        Is::Opens => return,
        Is::Asks(asking, _) => {
            asks(nova, AskPasswords::Leave(asking.wish().id));
            return;
        }
        // It did not even say how many it has.
        _ if matches!(there.many, Some(Err(_))) => {
            there.many = None;
            its.counted.remove(road);
            return;
        }
        _ => there.is = Is::Opens,
    }
    if std::mem::replace(&mut its.opens, true) {
        return;
    }
    // Before anybody goes to the other computer: what comes is sealed at once, and nobody has to come back for that.
    signed::seals(nova, |n, opened| {
        let its = n.my::<Crossing>();
        its.opens = false;
        let all = its.there.iter().filter(|(_, it)| matches!(it.is, Is::Opens));
        let all: Vec<_> = all.map(|(road, _)| road.clone()).collect();
        for road in all {
            let is = begins(n, &road, opened.clone());
            n.my::<Crossing>().there.entry(road).or_default().is = is;
        }
    });
}

fn begins(nova: &mut Nova, road: &str, opened: Result<(), String>) -> Is {
    let new = || Asking::new().ok_or_else(|| "This computer gave no random numbers. Try again".to_owned());
    match opened.and_then(|()| new()) {
        Err(why) => Is::Wrong(why),
        Ok(it) => {
            let id = asks(nova, AskPasswords::Bring { road: road.into(), wish: it.wish().clone() });
            nova.my::<Crossing>().waits.insert(id, (road.into(), What::Bring));
            Is::Asks(it, id)
        }
    }
}

/// An answer of an engine.
pub fn hear(nova: &mut Nova, road: &str, id: u64, got: Result<Got, No>) {
    if road != HERE {
        return;
    }
    let its = nova.my::<Crossing>();
    if let Some(it) = its.went.remove(&id) {
        return went(nova, it, got.is_ok());
    }
    let Some((from, what)) = its.waits.remove(&id) else { return };
    let there = its.there.entry(from.clone()).or_default();
    if matches!(what, What::Count) {
        there.many = Some(match got {
            Ok(Got::Passwords(GotPasswords::Count(many))) => Ok(many),
            Ok(_) => Err("It did not say what it has".into()),
            Err(no) => Err(no.words),
        });
        // Asked right after they came, it is what it had then. Later it may be less, and what is kept there after that is new.
        if let (Some(Ok(many)), Some(had)) = (&there.many, its.came.get(&from).copied())
            && (*many < had || matches!(there.is, Is::Came(..)))
        {
            let many = *many;
            knows_all(nova, from, many);
        }
        return;
    }
    // Taken back meanwhile, and perhaps asked again: this answer is for a key that is gone.
    if !matches!(&there.is, Is::Asks(_, of) if *of == id) {
        return;
    }
    let Is::Asks(asking, _) = take(&mut there.is) else { return };
    let came = match got {
        Ok(Got::Passwords(GotPasswords::Sealed(sealed))) => {
            asking.opens(&sealed).and_then(|all| signed::logins(nova).keep_all(all))
        }
        Ok(_) => Err("Something else came, and nothing was kept".into()),
        Err(no) => Err(no.words),
    };
    let is = match came {
        Ok((new, lost)) => {
            signed::doors(nova, &new);
            brings::done(nova);
            let many = nova.see::<Crossing>().there.get(&from).and_then(|it| it.many.clone());
            // What had no room here is still to come.
            if let (0, Some(Ok(many))) = (lost, many) {
                knows_all(nova, from.clone(), many);
                // Some may have been kept there since it was asked.
                nova.my::<Crossing>().counted.remove(&from);
            }
            Is::Came(new.len(), lost)
        }
        Err(why) => Is::Wrong(why),
    };
    nova.my::<Crossing>().there.entry(from).or_default().is = is;
}

/// All of them came here.
fn knows_all(nova: &mut Nova, from: String, many: u32) {
    if nova.my::<Crossing>().came.insert(from, many) == Some(many) {
        return;
    }
    let bytes = serde_json::to_vec(&nova.see::<Crossing>().came).unwrap_or_default();
    crate::over::shares(nova, CAME, &bytes);
    nova.keep(CAME, Some(bytes));
}

/// Another window of this computer heard it. Gives what is on the disk with it.
pub fn came_too(nova: &mut Nova, theirs: &[u8]) -> Vec<u8> {
    let came = &mut nova.my::<Crossing>().came;
    came.extend(serde_json::from_slice::<BTreeMap<_, _>>(theirs).unwrap_or_default());
    serde_json::to_vec(came).unwrap_or_default()
}

/// Before each picture: who looks at this wants to know how many there are, and who closed the question said no.
pub(super) fn turn(nova: &mut Nova) {
    signed::tells_doors(nova);
    let shut = nova.see::<Crossing>().question.as_ref().filter(|it| !nova.asks_or_does(it.asks)).map(|it| it.id);
    if let Some(id) = shut {
        nova.my::<Crossing>().question = None;
        asks(nova, AskPasswords::Says { id, gives: None });
    }
    if !in_sight(nova) {
        if !nova.see::<Crossing>().counted.is_empty() {
            let its = nova.my::<Crossing>();
            its.counted.clear();
            // What came was seen. The next time it is a line like any other.
            let seen = its.there.values_mut().filter(|it| !matches!(it.is, Is::Opens | Is::Asks(..)));
            seen.for_each(|it| it.is = Is::Rests);
        }
        return;
    }
    let its = nova.see::<Crossing>();
    let here = nova.desk.own_computers().into_iter().filter(|(_, it)| it.reach == Reach::Here);
    let roads = here.filter_map(|(_, it)| it.road.filter(|road| *road != HERE && !its.counted.contains(*road)));
    let roads: Vec<_> = roads.map(str::to_owned).collect();
    for road in roads {
        let id = asks(nova, AskPasswords::Count { road: road.clone() });
        let its = nova.my::<Crossing>();
        its.waits.insert(id, (road.clone(), What::Count));
        its.counted.insert(road);
    }
}

fn in_sight(nova: &Nova) -> bool {
    let list = || control::connected::in_front(nova) && works::several(&nova.desk);
    set_up::is_open(nova) || list() || control::whole::in_sight(nova)
}

// Where they are saved.

/// Mail, money and what opens the rest, as far as Nova knows them by their address.
const FIRST: &str = " americanexpress aol apple barclays binance capitalone chase citi coinbase discover fastmail fidelity \
                     gmail gmx google hsbc icloud ing klarna kraken live mail microsoft microsoftonline monzo n26 outlook \
                     paypal proton protonmail revolut santander schwab sparkasse stripe vanguard venmo web webmail \
                     wellsfargo wise yahoo zoho ";

fn comes_first(origin: &str) -> bool {
    let host = origin.split_once("://").map_or(origin, |it| it.1);
    let site = site_of(origin).unwrap_or_default();
    // `web.de` is a mailbox, and `web.example.com` is any page.
    let own = site.split('.').next().unwrap_or_default();
    FIRST.contains(&format!(" {own} "))
        || host.contains("bank")
        || host.starts_with("mail.")
        || host.starts_with("webmail.")
}

/// All that are saved here, by site and name, what comes first in front, and how many sites could not be read.
fn saved(nova: &mut Nova) -> (Vec<(String, String)>, usize) {
    let (all, mut found, mut unread) = (signed::logins(nova), vec![], 0);
    for door in signed::kept_doors(nova) {
        match all.names(&door) {
            Ok(names) => found.extend(names.into_iter().map(|name| (door.clone(), name))),
            Err(_) => unread += 1,
        }
    }
    found.sort_by_cached_key(|(door, name)| (!comes_first(door), site_of(door), door.clone(), name.clone()));
    found.dedup();
    (found, unread)
}

/// Another computer asks, and the engine here passed it on.
pub fn asked(nova: &mut Nova, road: &str, ask: PasswordsAsk) {
    if road != HERE {
        return;
    }
    let (all, unread) = saved(nova);
    let PasswordsAsk { id, device, name, wish } = ask;
    // Whoever knows of none does not say no in place of the person: another window may know of some.
    let Some(wish) = wish.filter(|_| !all.is_empty()) else {
        let many = Gives::Count(u32::try_from(all.len()).unwrap_or(u32::MAX));
        let gives = if all.is_empty() && unread > 0 { Gives::Unread } else { many };
        asks(nova, AskPasswords::Says { id, gives: Some(gives) });
        return;
    };
    // As the person calls it. What it says of itself is only for one that this window does not use.
    let own = nova.desk.own_computers().into_iter().find(|(_, it)| it.road == Some(&*device)).map(|(at, _)| at);
    let name = match own {
        Some(at) => nova.desk.nick(at),
        None if name.trim().is_empty() => "another computer".into(),
        None => name,
    };
    let first = all.iter().take_while(|(door, _)| comes_first(door)).count();
    let pick = |(door, name): &(String, String)| Pick {
        name: door.strip_prefix("https://").unwrap_or(door).into(),
        under: name.clone(),
        on: true,
    };
    let (one, two) = all.split_at(first);
    let mut picks = vec![
        Group { name: "Banks and mail", open: true, all: one.iter().map(pick).collect() },
        Group {
            name: if first == 0 { "Sites" } else { "Other sites" },
            open: two.len() <= FEW,
            all: two.iter().map(pick).collect(),
        },
    ];
    picks.retain(|it| !it.all.is_empty());
    // An engine asks for one computer at a time, so nobody waits for the answer to an older one.
    over(nova);
    let asks = nova.yes_or_no(question(&name, Picks(picks), unread, None));
    nova.my::<Crossing>().question = Some(Question { id, wish, device, name, all, unread, asks });
}

/// `why`: what was wrong with the last yes. That some could not be read stands there each time.
fn question(name: &str, picks: Picks, unread: usize, why: Option<String>) -> Ask {
    let bad = why.is_some();
    let mut line = why.unwrap_or_else(|| "They stay there, also after you remove that computer".into());
    if unread > 0 {
        line = format!("{}. {} could not be read", line.trim_end_matches('.'), count(unread, "sites"));
    }
    Ask {
        sign: Icon::Key,
        title: format!("Give your passwords to {name}?"),
        bad,
        line,
        picks: Some(picks),
        yes: "Give",
        by_itself: true,
        does: Box::new(gives),
        ..Ask::default()
    }
}

/// The person pressed it here. Whoever sits here has to show that it is them.
fn gives(nova: &mut Nova, yes: Yes) {
    // The one that they read. Whatever was asked since then is another question, and it is for another computer.
    let read = nova.see::<Crossing>().question.as_ref().filter(|it| it.asks == yes.id()).map(|it| it.id);
    let Some(id) = read else { return yes.ends(nova, Err(OVER.into())) };
    signed::says_hello(nova, NOT_GIVEN, true, move |n, opened| {
        let all = signed::logins(n);
        // It was taken back, or its time was over, while the system asked.
        let Some(it) = n.my::<Crossing>().question.take_if(|it| it.id == id) else {
            return yes.ends(n, Err(OVER.into()));
        };
        let picked: Vec<_> = yes.picks.on().into_iter().filter_map(|at| it.all.get(at).cloned()).collect();
        match opened.and_then(|()| all.gives(&it.wish, &picked)) {
            Err(why) => {
                let again = question(&it.name, yes.picks.clone(), it.unread, Some(why));
                n.my::<Crossing>().question = Some(it);
                yes.asks(n, again);
            }
            Ok((sealed, stay)) => {
                let sent = asks(n, AskPasswords::Says { id, gives: Some(Gives::Sealed(sealed)) });
                n.my::<Crossing>().went.insert(sent, Went { device: it.device, stay, breaks: false, yes });
            }
        }
    });
}

/// The engine took them, or nobody waited any more.
fn went(nova: &mut Nova, it: Went, took: bool) {
    if (took || it.breaks) && nova.my::<Crossing>().gave.insert(it.device) {
        let bytes = serde_json::to_vec(&nova.see::<Crossing>().gave).unwrap_or_default();
        crate::over::shares(nova, GAVE, &bytes);
        nova.keep(GAVE, Some(bytes));
    }
    if !took {
        return it.yes.ends(nova, Err(OVER.into()));
    }
    if it.stay > 0 {
        nova.tell(format!("{} did not open and stayed here", count(it.stay, "passwords")));
    }
    it.yes.ends(nova, Ok(()));
}

/// Another window of this computer gave some. Gives what is on the disk with it.
pub fn gave_too(nova: &mut Nova, theirs: &[u8]) -> Vec<u8> {
    let gave = &mut nova.my::<Crossing>().gave;
    gave.extend(serde_json::from_slice::<BTreeSet<_>>(theirs).unwrap_or_default());
    serde_json::to_vec(gave).unwrap_or_default()
}

/// The question goes, and nobody said no to it. What went already has its own end.
fn over(nova: &mut Nova) {
    if let Some(it) = nova.my::<Crossing>().question.take() {
        nova.asks_no_more(it.asks);
    }
}

/// Nobody waits for the answer any more.
pub fn cut(nova: &mut Nova, road: &str, id: Uuid) {
    if road == HERE && nova.see::<Crossing>().question.as_ref().is_some_and(|it| it.id == id) {
        over(nova);
    }
}

/// The line to an engine ended or begins anew. What the one here asked goes with it, or a yes to that would be for whoever
/// asks next.
pub fn left(nova: &mut Nova, road: &str) {
    if road == HERE {
        nova.my::<Crossing>().went.values_mut().for_each(|it| it.breaks = true);
        over(nova);
    }
}

/// Beside "Remove" of a computer: it keeps what it got.
pub fn keeps(nova: &Nova, device: &str) -> Option<String> {
    let gave = &nova.see::<Crossing>().gave;
    gave.contains(device).then(|| "It has passwords from here and keeps them".into())
}
