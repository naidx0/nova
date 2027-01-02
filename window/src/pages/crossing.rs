//! The saved passwords that another computer of the person has for this one, and the question at the one that has them. This
//! window makes a key for each request and opens with it what comes. The window over there shows who asks and what goes, each
//! with a tick, and after the yes and Windows Hello or Touch ID it seals that. The engines in between carry one piece that
//! they cannot read, see `passwords.rs` of `nova-host`. All else that a computer has comes without that, and the line with
//! its press is for both (`control/carries.rs`).
//!
//! What came, what is saved at both and what the person left out over there is settled: it is not offered again, whatever
//! becomes of it. Each has a number for that (`Marks`) and no name, and the same name at the same site has the same number.
//!
//! Only the engine of this very computer is listened to. Whoever has a window of theirs open on another computer can
//! neither see the question there nor answer it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::mem::take;

use nova_desk::{Computer, GAVE, HERE, MARKS, Reach, works};
use nova_model::computer::Kind;
use nova_model::passwords::{AskPasswords, Gives, GotPasswords, Marks, PasswordsAsk, Wish};
use nova_model::{Get, Got, No, Up, site_of};
use nova_pages::others::Login;
use nova_pages::{Asking, hello, mark, mark_of_one};
use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use super::brings::{self, count, fitted};
use super::{set_up, signed};
use crate::control;
use crate::float::{Ask, Group, Pick, Picks, Ticks, Yes};
use crate::nova::Nova;
use crate::start::Icon;

/// What is asked of the engine here has numbers from here on.
pub const MINE: u64 = 1 << 47;
const NOT_GIVEN: &str = concat!(hello!(), " didn't confirm, so nothing was sent");
const OVER: &str = "The request expired. Try again on that computer.";
const BRINGS: &str = "Import";
const NO_KEY: &str = "Something went wrong. Try again";
const NO_MORE: &str = "Canceled";
const NOT_THAT: &str = "Unexpected response. Nothing was saved.";
const STAYS: &str = "It stays there, even if you remove that computer";
/// So many stand there without a press.
const FEW: usize = 8;

/// What another computer has, and how far it is on its way here.
#[derive(Default)]
struct There {
    /// None: it did not say so far.
    has: Option<Result<Has, String>>,
    is: Is,
}

enum Has {
    /// The marks of its passwords.
    Which(Vec<u64>),
    /// An older Nova says only how many.
    Many(u32),
}

impl Has {
    /// How many of them are new here, and how many there are.
    fn new(&self, settled: &BTreeSet<u64>) -> (usize, usize) {
        match self {
            Self::Which(all) => (all.iter().filter(|it| !settled.contains(it)).count(), all.len()),
            Self::Many(many) => (*many as usize, *many as usize),
        }
    }
}

#[derive(Default)]
enum Is {
    #[default]
    Rests,
    /// The system asks here first, so that what comes can be sealed. In it are the marks of what was new at the press. None:
    /// the person wants all of them once more, or nobody knows which are new.
    Opens(Vec<u64>),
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
    /// That computer wants the password for one place, and `all` are those who sign in there.
    one: bool,
}

/// The password for one place that the person wants from another computer of theirs, for the page in front of them.
struct One {
    road: String,
    origin: String,
    name: Option<String>,
    far: Far,
    then: Box<dyn FnOnce(&mut Nova, Result<Vec<String>, String>)>,
}

/// How far that is. The number is that of what was asked of the engine last.
enum Far {
    /// Whether that computer has it at all. Nobody is asked before that.
    Looks(u64),
    /// The system asks here, so that what comes can be locked.
    Opens(u64),
    Asks(Asking, u64),
}

/// They are on their way to this computer, and the question in the window hears how it ends.
struct Went {
    device: String,
    /// The marks of those without a tick.
    left: Vec<u64>,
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
    one: Option<One>,
    /// By the number under which the engine heard of it.
    went: HashMap<u64, Went>,
    /// The computers that got passwords from here, by their public id. No site and no name, and no number either: what went
    /// at one time is less than what such a computer has.
    gave: BTreeSet<String>,
    /// The marks of what is not offered again: to this computer, and by this one to those that asked here.
    settled: BTreeSet<u64>,
    /// The public id of this computer, once another one said which passwords it has.
    me: Option<String>,
}

impl Crossing {
    pub fn knows(&mut self, kept: &[(String, Vec<u8>)]) {
        self.gave = read(kept, GAVE);
        self.settled = read(kept, MARKS);
    }
}

fn read<T: DeserializeOwned + Default>(kept: &[(String, Vec<u8>)], piece: &str) -> T {
    let bytes = kept.iter().find(|(name, _)| name == piece).map(|it| &it.1);
    bytes.and_then(|it| serde_json::from_slice(it).ok()).unwrap_or_default()
}

/// What is said of the passwords of one computer, and of what its press does.
pub struct Line {
    pub road: String,
    pub name: String,
    pub made: Kind,
    pub says: String,
    /// What the press does.
    pub next: Option<&'static str>,
    pub came: bool,
    /// There is nothing new. It is no news, and a press asks for all of them once more.
    pub old: bool,
    /// It said what it has. One that could not is no news where nobody asked for it.
    pub knows: bool,
}

impl Line {
    /// Some are new there, and a press brings them.
    pub fn is_new(&self) -> bool {
        self.next == Some(BRINGS)
    }
}

/// All computers, also one that has nothing: there it says so.
pub fn lines(nova: &Nova) -> Vec<Line> {
    let (d, its) = (&nova.desk, nova.see::<Crossing>());
    let one = |(at, it): (usize, Computer<'_>)| {
        let road = it.road.filter(|road| *road != HERE)?;
        let there = its.there.get(road);
        let begun = there.is_some_and(|it| !matches!(it.is, Is::Rests));
        // While its line is made anew what it has stays in sight.
        let known = it.reach == Reach::Coming && there.is_some_and(|it| it.has.is_some());
        if it.reach != Reach::Here && !begun && !known {
            return None;
        }
        let name = d.nick(at);
        let (says, next, came) = match there.map(|it| (&it.is, &it.has)) {
            Some((Is::Opens(_), _)) => (concat!(hello!(), " will ask you first").into(), Some("Cancel"), false),
            Some((Is::Asks(..), _)) => (format!("Approve on {name}"), Some("Cancel"), false),
            Some((Is::Came(0, 0), _)) => ("You already have all passwords".into(), None, true),
            Some((Is::Came(new, lost), _)) => (fitted(*new, *lost), None, true),
            Some((Is::Wrong(why), _) | (Is::Rests, Some(Err(why)))) => (why.clone(), Some("Retry"), false),
            Some((Is::Rests, Some(Ok(has)))) => match has.new(&its.settled) {
                (_, 0) => ("No passwords saved there".into(), None, false),
                (0, _) => ("No new passwords".into(), None, true),
                (new, all) => (count(new, if new == all { "passwords" } else { "new passwords" }), Some(BRINGS), false),
            },
            Some((Is::Rests, None)) | None => (String::new(), None, false),
        };
        let knows = there.is_some_and(|it| matches!(it.has, Some(Ok(_))));
        Some(Line { road: road.into(), name, made: it.made, says, next, came, old: came && !begun, knows })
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
        Is::Opens(_) => return,
        Is::Asks(asking, _) => {
            asks(nova, AskPasswords::Leave(asking.wish().id));
            return;
        }
        // It did not even say what it has.
        _ if matches!(there.has, Some(Err(_))) => {
            there.has = None;
            its.counted.remove(road);
            return;
        }
        _ => {
            there.is = Is::Opens(match &there.has {
                Some(Ok(Has::Which(all))) => all.iter().copied().filter(|it| !its.settled.contains(it)).collect(),
                _ => vec![],
            })
        }
    }
    if std::mem::replace(&mut its.opens, true) {
        return;
    }
    // Before anybody goes to the other computer: what comes is sealed at once, and nobody has to come back for that.
    signed::seals(nova, true, |n, opened| {
        let opened = opened.and_then(|()| locks(n));
        let its = n.my::<Crossing>();
        its.opens = false;
        let all = its.there.iter_mut().filter_map(|(road, it)| match &mut it.is {
            Is::Opens(only) => Some((road.clone(), take(only))),
            _ => None,
        });
        for (road, only) in all.collect::<Vec<_>>() {
            let is = begins(n, &road, only, opened.clone());
            n.my::<Crossing>().there.entry(road).or_default().is = is;
        }
    });
}

fn begins(nova: &mut Nova, road: &str, mut only: Vec<u64>, opened: Result<(), String>) -> Is {
    if !only.is_empty() {
        let settled = &nova.see::<Crossing>().settled;
        only.retain(|it| !settled.contains(it));
        // Another window of this computer brought them while the system asked.
        if only.is_empty() {
            return Is::Rests;
        }
    }
    let new = || Asking::new().ok_or_else(|| NO_KEY.to_owned());
    match opened.and_then(|()| new()) {
        Err(why) => Is::Wrong(why),
        Ok(it) => {
            let wish = Wish { only, ..it.wish().clone() };
            let id = asks(nova, AskPasswords::Bring { road: road.into(), wish });
            nova.my::<Crossing>().waits.insert(id, (road.into(), What::Bring));
            Is::Asks(it, id)
        }
    }
}

/// The password for one place, from another computer of the person, for who presses "Ask MacBook for it". `origin` is the very
/// address where the form stands. `name`: who signs in there, or None when nobody here knows. One yes at that computer, and it
/// is kept here, in the place of an older one. `then` gets the names that came, or words that can be shown as they are. One at
/// a time: a new one ends the one before.
pub fn ask_for_one(
    nova: &mut Nova,
    road: &str,
    origin: &str,
    name: Option<&str>,
    then: impl FnOnce(&mut Nova, Result<Vec<String>, String>) + 'static,
) {
    no_more_of_one(nova);
    let id = asks(nova, AskPasswords::Count { road: road.into() });
    let (road, origin, name, then) = (road.into(), origin.into(), name.map(str::to_owned), Box::new(then));
    nova.my::<Crossing>().one = Some(One { road, origin, name, far: Far::Looks(id), then });
}

/// The person does not want it any more, or the page where they wanted it is gone. The question over there goes.
pub fn no_more_of_one(nova: &mut Nova) {
    let Some(it) = nova.my::<Crossing>().one.take() else { return };
    if let Far::Asks(asking, _) = &it.far {
        asks(nova, AskPasswords::Leave(asking.wish().id));
    }
    (it.then)(nova, Err(NO_MORE.into()));
}

/// The engine said something for the one that the person wants.
fn heard_of_one(nova: &mut Nova, mut it: One, got: Result<Got, No>) {
    let from = name_of(nova, &it.road);
    let none = || format!("{from} has no password for {}", place(&it.origin));
    let words = match (it.far, got) {
        (_, Err(no)) => no.words,
        (Far::Looks(id), Ok(Got::Passwords(GotPasswords::Which(marks)))) => {
            let is_there = it.name.as_ref().is_none_or(|name| marks.all.contains(&mark(&marks.of, &it.origin, name)));
            if is_there {
                let only = vec![mark_of_one(&marks.of, &it.origin, it.name.as_deref())];
                it.far = Far::Opens(id);
                nova.my::<Crossing>().one = Some(it);
                return signed::seals(nova, true, move |n, opened| wishes_one(n, id, only, opened));
            }
            none()
        }
        (Far::Looks(_), Ok(Got::Passwords(GotPasswords::Count(many)))) if many > 0 => {
            format!("Update Nova on {from} first")
        }
        (_, Ok(Got::Passwords(GotPasswords::Count(_)))) => none(),
        (Far::Asks(asking, _), Ok(Got::Passwords(GotPasswords::Sealed(sealed)))) => {
            let is_it = |its: &Login| its.origin == it.origin && it.name.as_ref().is_none_or(|name| *name == its.name);
            let all = asking
                .opens(&sealed)
                .and_then(|all| if !all.is_empty() && all.iter().all(is_it) { Ok(all) } else { Err(NOT_THAT.into()) });
            let keys = signed::logins(nova);
            let kept = all.and_then(|all| locks(nova).map(|()| all)).and_then(|all| {
                let one = |it: Login| keys.keep(&it.origin, &it.name, it.secret).map(|()| it.name);
                all.into_iter().map(one).collect::<Result<Vec<_>, _>>()
            });
            if let Ok(names) = &kept {
                let new: Vec<_> = names.iter().map(|name| (it.origin.clone(), name.clone())).collect();
                signed::doors(nova, &new);
            }
            return (it.then)(nova, kept);
        }
        _ => NOT_THAT.into(),
    };
    (it.then)(nova, Err(words));
}

/// It is there, and the system asked here. Now the person over there is asked.
fn wishes_one(nova: &mut Nova, id: u64, only: Vec<u64>, opened: Result<(), String>) {
    // Another one is wanted since, or none.
    let Some(mut it) = nova.my::<Crossing>().one.take_if(|it| matches!(it.far, Far::Opens(its) if its == id)) else {
        return;
    };
    match opened.and_then(|()| locks(nova)).and_then(|()| Asking::new().ok_or_else(|| NO_KEY.to_owned())) {
        Err(why) => (it.then)(nova, Err(why)),
        Ok(asking) => {
            let wish = Wish { only, ..asking.wish().clone() };
            let id = asks(nova, AskPasswords::Bring { road: it.road.clone(), wish });
            it.far = Far::Asks(asking, id);
            nova.my::<Crossing>().one = Some(it);
        }
    }
}

fn name_of(nova: &Nova, road: &str) -> String {
    let at = nova.desk.own_computers().into_iter().find(|(_, it)| it.road == Some(road)).map(|(at, _)| at);
    at.map_or_else(|| "That computer".into(), |at| nova.desk.nick(at))
}

/// What comes from another computer never lies open here.
fn locks(nova: &mut Nova) -> Result<(), String> {
    if signed::logins(nova).can_seal() { Ok(()) } else { Err(nova_pages::ONLY_LOCKED.into()) }
}

/// An address as a person reads it.
fn place(origin: &str) -> &str {
    origin.strip_prefix("https://").unwrap_or(origin)
}

/// An answer of an engine.
pub fn hear(nova: &mut Nova, road: &str, id: u64, got: Result<Got, No>) {
    if road != HERE {
        return;
    }
    let its = nova.my::<Crossing>();
    if let Some(it) = its.one.take_if(|it| matches!(it.far, Far::Looks(of) | Far::Asks(_, of) if of == id)) {
        return heard_of_one(nova, it, got);
    }
    if let Some(it) = its.went.remove(&id) {
        return went(nova, it, got.is_ok());
    }
    let Some((from, what)) = its.waits.remove(&id) else { return };
    if matches!(what, What::Count) {
        let has = match got {
            Ok(Got::Passwords(GotPasswords::Which(marks))) => Ok(which(nova, marks)),
            Ok(Got::Passwords(GotPasswords::Count(many))) => Ok(Has::Many(many)),
            Ok(_) => Err("The other computer sent nothing".into()),
            Err(no) => Err(no.words),
        };
        let its = nova.my::<Crossing>();
        let there = its.there.entry(from).or_default();
        // What came stands there until it was seen, but for something that is new since then.
        if matches!(&has, Ok(it @ Has::Which(_)) if it.new(&its.settled).0 > 0) && matches!(there.is, Is::Came(..)) {
            there.is = Is::Rests;
        }
        there.has = Some(has);
        return;
    }
    let there = its.there.entry(from.clone()).or_default();
    // Taken back meanwhile, and perhaps asked again: this answer is for a key that is gone.
    if !matches!(&there.is, Is::Asks(_, of) if *of == id) {
        return;
    }
    let Is::Asks(asking, _) = take(&mut there.is) else { return };
    // What was new there is gone since. What there is now is asked anew.
    if matches!(got, Ok(Got::Passwords(GotPasswords::Count(_)))) {
        its.counted.remove(&from);
        return;
    }
    let came = match got {
        Ok(Got::Passwords(GotPasswords::Sealed(sealed))) => asking.opens(&sealed).and_then(|all| {
            let names: Vec<_> = all.iter().map(|it| (it.origin.clone(), it.name.clone())).collect();
            signed::logins(nova).keep_all(all, true).map(|it| (names, it))
        }),
        Ok(_) => Err(NOT_THAT.into()),
        Err(no) => Err(no.words),
    };
    let is = match came {
        Ok((mut names, nova_pages::Took { new, here, lost, coded, .. })) => {
            // Of those that were here an import can have left them out of the list, when it was cut.
            signed::doors(nova, &[new.clone(), here].concat());
            brings::done(nova);
            // What had no room is not here, and is still to come.
            let keys = signed::logins(nova);
            names.retain(|it| !coded.contains(it));
            names.retain(|(door, name)| lost == 0 || keys.names(door).is_ok_and(|all| all.contains(name)));
            if let Some(me) = nova.see::<Crossing>().me.clone() {
                settles(nova, names.iter().map(|(door, name)| mark(&me, door, name)));
            }
            Is::Came(new.len(), lost + coded.len())
        }
        Err(why) => Is::Wrong(why),
    };
    nova.my::<Crossing>().there.entry(from).or_default().is = is;
}

/// Another computer said which passwords it has. What the person left out there and what is saved here as well is settled.
fn which(nova: &mut Nova, marks: Marks) -> Has {
    let Marks { of, all, left } = marks;
    settles(nova, left);
    if all.iter().any(|it| !nova.see::<Crossing>().settled.contains(it)) {
        let here: Vec<_> = saved(nova).0.iter().map(|(door, name)| mark(&of, door, name)).collect();
        settles(nova, here.into_iter().filter(|it| all.contains(it)));
    }
    nova.my::<Crossing>().me = Some(of);
    Has::Which(all)
}

/// These are not offered again. Every window of this computer knows it, also after a new start.
fn settles(nova: &mut Nova, marks: impl IntoIterator<Item = u64>) {
    let settled = &mut nova.my::<Crossing>().settled;
    let had = settled.len();
    settled.extend(marks);
    if settled.len() > had {
        let bytes = serde_json::to_vec(settled).unwrap_or_default();
        crate::over::shares(nova, MARKS, &bytes);
        nova.keep(MARKS, Some(bytes));
    }
}

/// The person does not want those that are new there. An older Nova says only how many they are, so they stay on offer.
pub fn leaves(nova: &mut Nova, road: &str) {
    if let Some(Some(Ok(Has::Which(all)))) = nova.see::<Crossing>().there.get(road).map(|it| &it.has) {
        let all = all.clone();
        settles(nova, all);
    }
}

/// Before each picture: who looks at this wants to know what there is, and who closed the question said no.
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
            for it in its.there.values_mut() {
                match it.is {
                    Is::Opens(_) | Is::Asks(..) => {}
                    // That was seen. What the other one had before is no word any more about what is new.
                    Is::Came(..) => *it = There::default(),
                    Is::Rests | Is::Wrong(_) => it.is = Is::Rests,
                }
            }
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

/// Something was asked for, and no answer came so far.
#[cfg(test)]
pub fn waits(nova: &Nova) -> bool {
    !nova.see::<Crossing>().waits.is_empty()
}

/// The same for what the other computers have.
#[cfg(test)]
pub fn counts(nova: &Nova) -> bool {
    nova.see::<Crossing>().waits.values().any(|it| matches!(it.1, What::Count))
}

/// Somebody looks at what the other computers have.
pub fn in_sight(nova: &Nova) -> bool {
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
    let (mut all, unread) = saved(nova);
    let PasswordsAsk { id, device, name, wish, which } = ask;
    let its = |(door, name): &(String, String)| mark(&device, door, name);
    let is_one = |(door, name): &(String, String)| {
        let only = wish.as_ref().map(|it| &it.only);
        only.is_some_and(|it| [None, Some(&**name)].iter().any(|name| it.contains(&mark_of_one(&device, door, *name))))
    };
    let one = all.iter().any(is_one);
    if one {
        all.retain(is_one);
        // The question names one place, and whatever else was wanted is not in there.
        let door = all[0].0.clone();
        all.retain(|it| it.0 == door);
    } else if let Some(wish) = wish.as_ref().filter(|it| !it.only.is_empty()) {
        all.retain(|it| wish.only.contains(&its(it)));
    }
    let settled = &nova.see::<Crossing>().settled;
    // Whoever knows of none does not say no in place of the person: another window may know of some.
    let Some(wish) = wish.filter(|_| !all.is_empty()) else {
        let gives = if all.is_empty() && unread > 0 {
            Gives::Unread
        } else if which && !all.is_empty() {
            let all: Vec<_> = all.iter().map(its).collect();
            let left = all.iter().copied().filter(|it| settled.contains(it)).collect();
            Gives::Which(Marks { of: device, all, left })
        } else {
            Gives::Count(u32::try_from(all.len()).unwrap_or(u32::MAX))
        };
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
    if one {
        over(nova);
        let asks = nova.yes_or_no(question_of_one(&name, &all, None));
        nova.my::<Crossing>().question = Some(Question { id, wish, device, name, all, unread: 0, asks, one });
        return;
    }
    let first = all.iter().take_while(|(door, _)| comes_first(door)).count();
    // What they left out before has no tick, so that nobody gives it by mistake.
    let pick = |it: &(String, String)| Pick {
        name: it.0.strip_prefix("https://").unwrap_or(&it.0).into(),
        under: it.1.clone(),
        on: !settled.contains(&its(it)),
        ..Pick::default()
    };
    let (one, two) = all.split_at(first);
    let mut picks = vec![
        Group { name: "Banking and email", ticks: Ticks::All, open: true, all: one.iter().map(pick).collect() },
        Group {
            name: if first == 0 { "Sites" } else { "Other sites" },
            ticks: Ticks::All,
            open: two.len() <= FEW,
            all: two.iter().map(pick).collect(),
        },
    ];
    picks.retain(|it| !it.all.is_empty());
    // An engine asks for one computer at a time, so nobody waits for the answer to an older one.
    over(nova);
    let asks = nova.yes_or_no(question(&name, Picks(picks), unread, None));
    nova.my::<Crossing>().question = Some(Question { id, wish, device, name, all, unread, asks, one: false });
}

/// `why`: what was wrong with the last yes. That some could not be read stands there each time.
fn question(name: &str, picks: Picks, unread: usize, why: Option<String>) -> Ask {
    let bad = why.is_some();
    let mut line = why.unwrap_or_else(|| "They stay on that computer even if you remove it from Nova".into());
    if unread > 0 {
        line = format!("{}. {} couldn't be read", line.trim_end_matches('.'), count(unread, "sites"));
    }
    Ask {
        sign: Icon::Key,
        title: format!("Send your passwords to {name}?"),
        bad,
        line,
        picks: Some(picks),
        yes: "Send",
        by_itself: true,
        does: Box::new(gives),
        ..Ask::default()
    }
}

/// The same for one place. Of several who sign in there the person picks, and none of them has a tick before that.
fn question_of_one(name: &str, all: &[(String, String)], why: Option<(String, Picks)>) -> Ask {
    let site = all.first().map_or("", |it| place(&it.0));
    let who = match all {
        [(_, who)] if !who.is_empty() => format!("As {who}. {STAYS}."),
        _ => STAYS.into(),
    };
    let pick = |it: &(String, String)| Pick {
        name: it.1.clone(),
        under: String::new(),
        does: String::new(),
        on: false,
        sides: None,
    };
    let each =
        || Picks(vec![Group { name: "Sign-ins", ticks: Ticks::Each, open: true, all: all.iter().map(pick).collect() }]);
    let bad = why.is_some();
    let (line, picks) = why.map_or_else(|| (who, each()), |(why, picks)| (why, picks));
    Ask {
        sign: Icon::Key,
        title: format!("Send your password for {site} to {name}?"),
        bad,
        line,
        picks: (all.len() > 1).then_some(picks),
        yes: "Send",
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
        let on = if it.one && it.all.len() == 1 { vec![0] } else { yes.picks.on() };
        let (picked, left): (Vec<_>, Vec<_>) = it.all.iter().enumerate().partition(|(at, _)| on.contains(at));
        let picked: Vec<_> = picked.into_iter().map(|(_, it)| it.clone()).collect();
        match opened.and_then(|()| all.gives(&it.wish, &picked)) {
            Err(why) => {
                let again = match it.one {
                    true => question_of_one(&it.name, &it.all, Some((why, yes.picks.clone()))),
                    false => question(&it.name, yes.picks.clone(), it.unread, Some(why)),
                };
                n.my::<Crossing>().question = Some(it);
                yes.asks(n, again);
            }
            Ok((sealed, stay)) => {
                // Who gives one password said nothing of the others.
                let left = left
                    .into_iter()
                    .filter(|_| !it.one)
                    .map(|(_, (door, name))| mark(&it.device, door, name))
                    .collect();
                let sent = asks(n, AskPasswords::Says { id, gives: Some(Gives::Sealed(sealed)) });
                n.my::<Crossing>().went.insert(sent, Went { device: it.device, left, stay, breaks: false, yes });
            }
        }
    });
}

/// The engine took them, or nobody waited any more.
fn went(nova: &mut Nova, it: Went, took: bool) {
    if took || it.breaks {
        settles(nova, it.left);
        if nova.my::<Crossing>().gave.insert(it.device) {
            let bytes = serde_json::to_vec(&nova.see::<Crossing>().gave).unwrap_or_default();
            crate::over::shares(nova, GAVE, &bytes);
            nova.keep(GAVE, Some(bytes));
        }
    }
    if !took {
        return it.yes.ends(nova, Err(OVER.into()));
    }
    if it.stay > 0 {
        nova.tell(format!("{} couldn't be unlocked and weren't sent", count(it.stay, "passwords")));
    }
    it.yes.ends(nova, Ok(()));
}

/// Another window of this computer gave some. Gives what is on the disk with it.
pub fn gave_too(nova: &mut Nova, theirs: &[u8]) -> Vec<u8> {
    both(&mut nova.my::<Crossing>().gave, theirs)
}

/// The same for what is settled.
pub fn settled_too(nova: &mut Nova, theirs: &[u8]) -> Vec<u8> {
    both(&mut nova.my::<Crossing>().settled, theirs)
}

fn both<T: Ord + Serialize + DeserializeOwned>(mine: &mut BTreeSet<T>, theirs: &[u8]) -> Vec<u8> {
    mine.extend(serde_json::from_slice::<BTreeSet<T>>(theirs).unwrap_or_default());
    serde_json::to_vec(mine).unwrap_or_default()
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
    gave.contains(device).then(|| "It has passwords from this computer and keeps them".into())
}
