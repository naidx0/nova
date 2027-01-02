//! The other computers and phones: who may use this one, which ones this window uses, and how one is added. The keys and
//! the way between them are the engine's (`nova-road`). It stands in the list "Connected".
//!
//! The digits are shown or typed, never written down: they go with the list, with Cancel, and when their time is over.

use std::collections::BTreeSet;
use std::future::Future;
use std::io;
use std::time::Duration;

use nova_desk::{HERE, Reach};
use nova_model::{Get, Got, No, Up};
use nova_road::{Control, DEVICE_CODE, EndpointId, Invitation, MANY, NoWords, Peer, Shown, Unpaired, Words};
use stencil_ui::{Document, Event, NodeId, ScrollBlock, ui};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::oneshot::{Receiver, channel};
use tokio::time::{sleep, timeout};

use crate::areas::Area;
use crate::control;
use crate::engine::Talk;
use crate::float::{Ask, Yes};
use crate::news::News;
use crate::nova::Nova;
use crate::press::{drawn, ends, focus, hand, press, soon};
use crate::rooms;
use crate::start::Icon;

#[cfg(test)]
mod round;
#[cfg(test)]
pub mod tests;

#[cfg(test)]
mod found;

/// While they are shown: how often it is looked whether the other one came.
const LOOK: f64 = 2.0;
const LINK: &str = "join-link";
const DIGITS: &str = "join-digits";
/// What is asked of another computer has numbers from here on.
pub const MINE: u64 = 1 << 42;

#[derive(Default)]
pub enum Step {
    #[default]
    No,
    /// The link and the digits for another device. Nothing until the engine made them.
    Offer { made: Option<Invitation>, words: Lead, until: f64, before: Vec<EndpointId>, phone: Option<Squares> },
    /// Those that another computer shows are typed here.
    Join { busy: bool },
    /// The other one came, with the link and the digits from here. What it is as long as it did not say more.
    Came(EndpointId, &'static str),
    #[cfg(test)]
    Sample,
}

/// The way for a phone: the page it goes to, and the picture its camera reads.
#[derive(Default)]
pub struct Squares {
    page: String,
    /// How many there are on a side, and the dark ones as one path.
    many: usize,
    dark: String,
}

impl Squares {
    fn of(page: String, made: &Invitation) -> io::Result<Self> {
        let rows = made.squares(&page)?;
        let mut dark = String::new();
        for (y, row) in rows.iter().enumerate() {
            let mut x = 0;
            for run in row.chunk_by(|a, b| a == b) {
                if run[0] {
                    dark += &format!("M{x} {y}h{0}v1h-{0}z", run.len());
                }
                x += run.len();
            }
        }
        Ok(Self { page, many: rows.len(), dark })
    }
}

#[derive(Default)]
pub struct Devices {
    work: Option<Runtime>,
    peers: Vec<Peer>,
    step: Step,
    /// What went wrong last, in one line.
    trouble: Option<String>,
    /// Its key waits for the person, and why. It is told before the system asks for it.
    closed: Option<String>,
    /// The next press removes this one.
    sure: Option<EndpointId>,
    /// The computers that the person is asked about.
    lets: Vec<Let>,
    /// Counts the links that they get.
    sent: u64,
    /// Counts the steps. An answer to one that is over is not for the next.
    count: u64,
    next_look: f64,
    /// Under which number the engine was asked whether there is any internet, and what it said. Until then there is.
    online: Option<(u64, bool)>,
    /// Done when the last thing about digits is.
    digits: Option<Receiver<()>>,
}

/// What leads to the link that is shown.
pub enum Lead {
    Comes,
    Is(Shown),
    /// Without a relay, with an engine from before and for a phone.
    No,
}

/// Whether another computer may use this one, too.
struct Let {
    road: String,
    /// The question in the window.
    asks: u64,
    /// The person said yes.
    yes: Option<Yes>,
    /// Under this number it got its link.
    sent: Option<u64>,
}

impl Devices {
    /// Those that only use this computer, by the key they have.
    pub fn phones(&self) -> Vec<[u8; 32]> {
        self.peers.iter().filter(|it| it.incoming && !it.outgoing).map(|it| *it.id.as_bytes()).collect()
    }

    pub fn any(&self) -> bool {
        !self.peers.is_empty()
    }
}

/// Has the engine do something, and the window hear of it when it is done.
pub fn ask<T: Send + 'static, F: Future<Output = io::Result<T>> + Send + 'static>(
    nova: &mut Nova,
    what: impl FnOnce(Control) -> F,
    then: impl FnOnce(&mut Nova, io::Result<T>) + Send + 'static,
) {
    let work = match nova.my::<Devices>().work.take() {
        Some(work) => Ok(work),
        None => Builder::new_multi_thread().worker_threads(1).enable_all().build(),
    };
    let (control, work) = match (Control::of(&nova.data), work) {
        (Ok(control), Ok(work)) => (control, work),
        // Else somebody waits for an answer that never comes.
        (Err(why), _) | (_, Err(why)) => return then(nova, Err(why)),
    };
    let (post, what) = (nova.post(), what(control));
    nova.my::<Devices>().work.insert(work).spawn(async move {
        let answer = what.await;
        post.send(move |nova| then(nova, answer));
    });
}

/// The same for what makes digits and what ends them: one after the other. Else a Cancel that comes late ends the next.
pub fn in_turn<T: Send + 'static, F: Future<Output = io::Result<T>> + Send + 'static>(
    nova: &mut Nova,
    what: impl FnOnce(Control) -> F + Send + 'static,
    then: impl FnOnce(&mut Nova, io::Result<T>) + Send + 'static,
) {
    let (done, next) = channel();
    let before = nova.my::<Devices>().digits.replace(next);
    ask(
        nova,
        |c| async move {
            if let Some(before) = before {
                _ = before.await;
            }
            let answer = what(c).await;
            _ = done.send(());
            answer
        },
        then,
    );
}

pub fn cancel(nova: &mut Nova) {
    in_turn(nova, |c| async move { c.cancel().await }, |_, _| ());
}

/// Asks who is there, and links with each computer that this window may use.
pub fn look(nova: &mut Nova) {
    ask(nova, |c| async move { c.devices().await }, looked);
}

fn looked(nova: &mut Nova, answer: io::Result<Vec<Peer>>) {
    match answer {
        Ok(peers) => {
            nova.my::<Devices>().closed = None;
            heard(nova, peers);
        }
        Err(why) if why.kind() == io::ErrorKind::ResourceBusy => {
            let it = nova.my::<Devices>();
            (it.trouble, it.closed) = (Some(why.to_string()), Some(why.to_string()));
        }
        // An engine without a way outside has none, and that is no news.
        Err(_) => {}
    }
}

fn heard(nova: &mut Nova, peers: Vec<Peer>) {
    if nova.see::<Devices>().peers != peers {
        nova.my::<Devices>().peers = peers;
        control::connected::devices_changed(nova);
    }
    let it = nova.see::<Devices>();
    if let Step::Offer { before, phone, .. } = &it.step
        && let Some(came) = it.peers.iter().find(|p| p.incoming && !before.contains(&p.id)).map(|p| p.id)
    {
        let what = if phone.is_some() { "A phone" } else { "Another computer" };
        step(nova, Step::Came(came, what));
    }
    roads(nova);
}

/// One talk for each computer that this window may use, and none for the others.
fn roads(nova: &mut Nova) {
    let Ok(control) = Control::of(&nova.data) else { return };
    let mine: Vec<_> = nova.see::<Devices>().peers.iter().filter(|p| p.outgoing).map(|p| p.id).collect();
    // One that another window took away can also be known here only from the disk.
    let kept: Vec<_> = nova.desk.own_computers().into_iter().filter_map(|it| it.1.road.map(str::to_owned)).collect();
    let kept = kept.into_iter().filter(|it| it.parse::<EndpointId>().is_ok());
    for road in nova.roads().into_iter().chain(kept).collect::<BTreeSet<_>>() {
        if road != HERE && !mine.iter().any(|id| id.to_string() == road) {
            nova.unlink(&road);
        }
    }
    crate::setup::knows(nova, &control, &mine.iter().map(ToString::to_string).collect::<Vec<_>>());
    for id in mine {
        let road = id.to_string();
        if !nova.roads().contains(&road) {
            nova.link(&road, |hear| Talk::start(control.road(id), hear));
        }
    }
}

/// What the last step showed is gone, and its digits are no longer good.
pub fn step(nova: &mut Nova, to: Step) {
    let it = nova.my::<Devices>();
    it.count += 1;
    (it.trouble, it.sure) = (None, None);
    let was = std::mem::replace(&mut it.step, to);
    // New digits take the place of the old ones by themselves.
    if matches!(was, Step::Offer { .. }) && !matches!(it.step, Step::Offer { .. }) {
        cancel(nova);
    }
    shows(nova);
}

/// All of what the step shows is in sight, also at the end of a long list.
fn shows(nova: &mut Nova) {
    nova.later(|doc, _| {
        if let Some(it) = drawn(doc, ".device") {
            doc.scroll_into_view(it, ScrollBlock::Nearest);
        }
    });
}

/// "Add a computer": the link and the digits at once.
pub fn adds(nova: &mut Nova) {
    let Some(why) = nova.see::<Devices>().closed.clone() else { return offer(nova, None) };
    control::connected::only_devices(nova);
    nova.my::<Devices>().trouble = Some(why);
}

/// `phone`: the page that a phone is sent to. Without one it is for another computer.
pub fn offer(nova: &mut Nova, phone: Option<String>) {
    control::connected::only_devices(nova);
    let before = nova.see::<Devices>().peers.iter().filter(|p| p.incoming).map(|p| p.id).collect();
    step(
        nova,
        Step::Offer {
            made: None,
            words: if phone.is_some() { Lead::No } else { Lead::Comes },
            until: f64::INFINITY,
            before,
            phone: phone.map(|page| Squares { page, ..Squares::default() }),
        },
    );
    let count = nova.see::<Devices>().count;
    in_turn(
        nova,
        |c| async move { c.invite().await },
        move |nova, answer| {
            let clock = nova.clock;
            let it = nova.my::<Devices>();
            if it.count != count {
                // Nobody saw these digits, so they are good for nobody.
                if !matches!(it.step, Step::Offer { .. }) {
                    cancel(nova);
                }
                return;
            }
            let page = if let Step::Offer { phone: Some(it), .. } = &it.step { Some(it.page.clone()) } else { None };
            let answer = answer.and_then(|new| Ok((page.map(|page| Squares::of(page, &new)).transpose()?, new)));
            match answer {
                Ok((squares, new)) => {
                    let leads = squares.is_none();
                    if let Step::Offer { made, until, phone, .. } = &mut it.step {
                        (*made, *until, *phone) = (Some(new), clock + DEVICE_CODE.as_secs_f64(), squares);
                    }
                    it.next_look = clock + LOOK;
                    shows(nova);
                    if leads {
                        words(nova, count);
                    }
                }
                Err(why) => {
                    step(nova, Step::No);
                    nova.my::<Devices>().trouble = Some(why.to_string());
                }
            }
        },
    );
}

/// The digits do not wait for them. Who gets none still has the link.
fn words(nova: &mut Nova, count: u64) {
    ask(
        nova,
        |c| async move { timeout(SAYS_WHY, c.words()).await.map_err(|_| io::ErrorKind::TimedOut)? },
        move |nova, answer| {
            let it = nova.my::<Devices>();
            if it.count == count
                && let Step::Offer { words, .. } = &mut it.step
            {
                *words = answer.map_or(Lead::No, Lead::Is);
            }
        },
    );
}

pub fn copies(nova: &mut Nova, link: String) {
    nova.copy(link);
    nova.tell("Copied. Send the code another way, not with the link.");
}

/// What one line of "Set up this computer" does.
pub type Does = std::rc::Rc<dyn Fn(&mut Nova)>;

/// Use the other computer's installed agents and plugins where they already work.
pub fn sessions(nova: &Nova) -> Vec<(Icon, String, Does)> {
    let d = &nova.desk;
    let mut items: Vec<(_, _, Does)> = vec![];
    for (at, computer) in d.own_computers() {
        let Some(road) = computer.road.filter(|road| *road != HERE && computer.reach == Reach::Here) else { continue };
        let Some(host) = d.host_on(road) else { continue };
        let road = road.to_owned();
        let label = format!("New session on {}", d.nick(at));
        let does = move |n: &mut Nova| {
            // It may have gone away or been unpaired since the menu opened.
            let available = n
                .desk
                .own_computers()
                .into_iter()
                .any(|(i, c)| i == at && c.road == Some(road.as_str()) && c.reach == Reach::Here);
            if !available || n.desk.host_on(&road) != Some(host) {
                return n.tell("That computer is no longer connected.");
            }
            if control::connected::in_front(n) {
                n.shut();
            }
            n.act_then_type(|d| {
                let thing = d.new_tab(nova_desk::Strip::Agent);
                d.choose_computer(thing, at);
            });
        };
        items.push((crate::marks::computer(computer.made), label, std::rc::Rc::new(does)));
    }
    items
}

pub fn join(nova: &mut Nova) {
    control::connected::only_devices(nova);
    step(nova, Step::Join { busy: false });
    nova.focus_on(LINK, None);
}

/// What begins a link that lets another computer in.
pub const INVITES: &str = "nova://join/";

/// Such a link was pressed, in another program or in a talk. It is filled in, and whoever pressed it types the digits: before
/// the sixth of them nothing goes to anybody, whoever the link is from.
pub fn pressed(nova: &mut Nova, link: &str) {
    let link = link.trim().to_owned();
    let it = nova.see::<Devices>();
    if matches!(&it.step, Step::Offer { made: Some(made), .. } if made.link() == link) {
        control::connected::only_devices(nova);
        return nova.tell("Open this link on the other computer");
    }
    if matches!(it.step, Step::Join { busy: true }) {
        return control::connected::only_devices(nova);
    }
    control::connected::only_devices(nova);
    step(nova, Step::Join { busy: false });
    let whole = is_whole(&link);
    if !whole {
        nova.my::<Devices>().trouble = Some("This link is incomplete. Copy it again".into());
    }
    nova.later(move |doc, _| {
        for (id, words) in [(LINK, &*link), (DIGITS, "")] {
            if let Some(field) = doc.get_element_by_id(id) {
                doc.set_input_value(field, words);
            }
        }
    });
    nova.focus_on(if whole { DIGITS } else { LINK }, None);
}

fn is_whole(link: &str) -> bool {
    link.trim().strip_prefix("nova://join/#").is_some_and(|it| it.len() == 97)
}

/// A link, or what somebody begins to type as one.
fn is_link(text: &str) -> bool {
    text.contains([':', '/'])
}

/// The link or all four words, to their last letter: whoever types the last word is not led away from it.
fn leads(text: &str) -> bool {
    let whole = |it: &Words| {
        let (typed, words) = (text.to_lowercase(), it.text());
        text.ends_with(|c: char| !c.is_alphanumeric())
            || words.rsplit(' ').next().is_some_and(|last| typed.ends_with(last))
    };
    is_whole(text) || Words::read(text).is_ok_and(|it| whole(&it))
}

/// What is wrong with the words so far. One that is still being typed is not wrong yet.
fn wrong(text: &str) -> Option<String> {
    let done = text.trim_end_matches(char::is_alphanumeric);
    let many = text.split(|c: char| !c.is_alphanumeric()).filter(|it| !it.is_empty()).count();
    match Words::read(if many > MANY { text } else { done }) {
        _ if is_link(text) => None,
        Err(why @ NoWords::Unknown(_)) => Some(why.to_string()),
        Err(NoWords::Count) if many > MANY => Some(NoWords::Count.to_string()),
        Err(NoWords::Wrong) => Some(NoWords::Wrong.to_string()),
        _ => None,
    }
}

/// So long a press waits before it says why nobody comes. It goes on behind that.
const SAYS_WHY: Duration = Duration::from_secs(15);
/// So long the engine can take to find out whether there is any internet.
const ASKS_WHY: Duration = Duration::from_secs(9);

const NEEDS: &str = "Enter the words or link and the six-digit code";

/// With the words or a link, and six digits, in their places.
fn connect(nova: &mut Nova, link: &str, digits: &str) {
    let it = nova.my::<Devices>();
    let Step::Join { busy } = &mut it.step else { return };
    if *busy {
        return;
    }
    let link = link.trim().to_owned();
    // As they are shown, and as people write them.
    let six: String = digits.chars().filter(|c| !c.is_whitespace()).collect();
    let no = match Words::read(&link) {
        _ if link.starts_with(INVITES) => None,
        Ok(_) => None,
        Err(why @ (NoWords::Unknown(_) | NoWords::Wrong)) if !is_link(&link) => Some(why.to_string()),
        Err(_) => Some(NEEDS.into()),
    };
    let six_is = six.len() == 6 && six.bytes().all(|b| b.is_ascii_digit());
    if let Some(no) = no.or_else(|| (!six_is).then(|| NEEDS.into())) {
        it.trouble = Some(no);
        return;
    }
    (*busy, it.trouble) = (true, None);
    // Each press is one of its own: what is said of an earlier one comes too late.
    it.count += 1;
    let count = it.count;
    it.online = None;
    while_it_waits(nova, count, SAYS_WHY - ASKS_WHY, |nova| {
        let it = nova.my::<Devices>();
        it.sent += 1;
        let id = MINE + it.sent;
        it.online = Some((id, true));
        nova.ask_road(HERE, Up::Get { id, get: Get::Online });
    });
    while_it_waits(nova, count, SAYS_WHY, |nova| {
        let it = nova.my::<Devices>();
        let why = if matches!(it.online, Some((_, false))) { Unpaired::Offline } else { Unpaired::Silent };
        it.trouble = Some(why.to_string());
    });
    ask(
        nova,
        |c| async move { c.pair(&link, &six).await },
        move |nova, answer| {
            // One that came in counts, also when nobody waits for it any longer.
            let waits = nova.see::<Devices>().count == count;
            match answer {
                Ok(id) => {
                    rooms::joined(nova, id.to_string());
                    control::whole::begins(nova);
                    if waits {
                        step(nova, Step::No);
                        control::shop::from_top(nova);
                    }
                    look(nova);
                }
                Err(why) if waits => {
                    let it = nova.my::<Devices>();
                    (it.step, it.trouble) = (Step::Join { busy: false }, Some(why.to_string()));
                    control::itself::fill(nova, DIGITS, "");
                    let words = Unpaired::of(&why) == Some(Unpaired::Words);
                    nova.focus_on(if words { LINK } else { DIGITS }, None);
                }
                Err(_) => {}
            }
        },
    );
}

/// So much later, when this press of Connect still waits for its answer.
fn while_it_waits(nova: &mut Nova, count: u64, long: Duration, then: impl FnOnce(&mut Nova) + Send + 'static) {
    let waits = move |nova: &Nova| {
        let it = nova.see::<Devices>();
        it.count == count && matches!(it.step, Step::Join { busy: true })
    };
    ask(
        nova,
        move |_| async move {
            sleep(long).await;
            Ok(())
        },
        move |nova, _| {
            if waits(nova) {
                then(nova)
            }
        },
    );
}

/// A computer came in. It is the person's own, so mostly they want both on both, but that lets it do everything here, and a
/// link can come from anybody: so it is asked, by the name that it has itself.
pub fn both(nova: &mut Nova, road: &str) {
    let it = nova.see::<Devices>();
    let known =
        it.peers.iter().any(|p| p.incoming && p.id.to_string() == road) || it.lets.iter().any(|l| l.road == road);
    let its = nova.desk.computer_at(road).map(|it| (it.name.to_owned(), it.made));
    if let Some((name, made)) = its.filter(|_| !known && control::connected::in_front(nova)) {
        let at = road.to_owned();
        let asks = nova.yes_or_no(Ask {
            sign: crate::marks::computer(made),
            title: format!("Let {name} use this computer?"),
            line: "It gets full access to this computer".into(),
            yes: "Allow",
            grave: true,
            by_itself: true,
            does: Box::new(move |n, yes| lets(n, at, yes)),
            ..Ask::default()
        });
        nova.my::<Devices>().lets.push(Let { road: road.into(), asks, yes: None, sent: None });
    }
}

/// It gets a link and digits of its own from here, on the line that is there already.
fn lets(nova: &mut Nova, road: String, yes: Yes) {
    let Some(it) = nova.my::<Devices>().lets.iter_mut().find(|it| it.road == road) else { return yes.leaves(nova) };
    it.yes = Some(yes);
    control::shop::from_top(nova);
    in_turn(
        nova,
        |c| async move { c.invite().await },
        move |nova, answer| {
            let its = nova.my::<Devices>();
            let Some(it) = its.lets.iter_mut().find(|it| it.road == road) else {
                // It is gone, so these digits are for nobody.
                return cancel(nova);
            };
            match answer {
                Ok(made) => {
                    its.sent += 1;
                    let id = MINE + its.sent;
                    it.sent = Some(id);
                    let get = Get::Join { link: made.link().into(), digits: made.digits().into() };
                    nova.ask_road(&road, Up::Get { id, get });
                }
                Err(why) => {
                    if let Some(yes) = take(&mut its.lets, |it| it.road == road).and_then(|it| it.yes) {
                        yes.ends(nova, Err(why.to_string()));
                    }
                }
            }
        },
    );
}

fn take(lets: &mut Vec<Let>, which: impl Fn(&Let) -> bool) -> Option<Let> {
    lets.iter().position(which).map(|at| lets.remove(at))
}

/// What a computer came to with its link. Only the one that was asked answers. An older engine says no to what it does not know.
pub fn hear(nova: &mut Nova, road: &str, id: u64, got: Result<Got, No>) {
    if let Some((_, online)) = nova.my::<Devices>().online.as_mut().filter(|it| it.0 == id) {
        *online = !matches!(got, Ok(Got::Online(false)));
        return;
    }
    let lets = &mut nova.my::<Devices>().lets;
    let Some(it) = take(lets, |it| it.road == road && it.sent == Some(id)) else { return };
    let last = !lets.iter().any(|it| it.sent.is_some());
    // Nobody used these digits. Those of another one are newer, and stay.
    if got.is_err() && last {
        cancel(nova);
    }
    if let Some(yes) = it.yes {
        yes.ends(nova, got.map(|_| ()).map_err(|no| no.words));
    }
    look(nova);
}

/// Before each picture: a computer that is away waits for no answer. When it comes back it asks again.
pub fn gave_up(nova: &mut Nova) {
    if nova.see::<Devices>().lets.is_empty() {
        return;
    }
    let mut stay = Vec::new();
    for it in std::mem::take(&mut nova.quiet::<Devices>().lets) {
        let here = nova.desk.computer_at(&it.road).filter(|at| at.reach != Reach::Away);
        if it.yes.is_none() && !nova.still_asks(it.asks) {
            // The person said no.
            control::shop::from_top(nova);
        } else if here.is_some() {
            stay.push(it);
        } else {
            nova.asks_no_more(it.asks);
            if it.sent.is_some() {
                cancel(nova);
            }
            rooms::joined(nova, it.road);
        }
    }
    nova.quiet::<Devices>().lets = stay;
}

/// The first press asks, the second does it.
fn remove(nova: &mut Nova, id: EndpointId) {
    let it = nova.my::<Devices>();
    if it.sure != Some(id) {
        it.sure = Some(id);
        return;
    }
    it.sure = None;
    rooms::left(nova, &id.to_string());
}

/// It draws nothing. It sees when the engine is there, when the list is left, and when the time of the digits is over.
#[derive(Default)]
pub struct Watch {
    there: bool,
}

impl Area for Watch {
    fn draw(&mut self, _: &mut Document, _: &Nova, _: &News) {}

    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        let there = nova.desk.computers().iter().any(|c| c.road == Some(HERE) && c.reach == Reach::Here);
        if there && !std::mem::replace(&mut self.there, there) {
            soon(doc, look);
        }
        self.there = there;
        let it = nova.see::<Devices>();
        if matches!(it.step, Step::No) {
            return None;
        }
        if !control::connected::in_front(nova) {
            soon(doc, |n| step(n, Step::No));
            return None;
        }
        let Step::Offer { made: Some(_), until, .. } = it.step else { return None };
        if nova.clock >= until {
            soon(doc, |n| {
                step(n, Step::No);
                n.my::<Devices>().trouble = Some("This code has expired".into());
            });
            return None;
        }
        if nova.clock >= it.next_look {
            soon(doc, |n| {
                n.my::<Devices>().next_look = n.clock + LOOK;
                look(n);
            });
        }
        Some(it.next_look.max(nova.clock).min(until))
    }
}

/// Nothing is under way with another one.
pub fn rests(nova: &Nova) -> bool {
    matches!(nova.see::<Devices>().step, Step::No)
}

/// The link for another computer is there or comes at once.
pub fn is_shown(nova: &Nova) -> bool {
    matches!(nova.see::<Devices>().step, Step::Offer { phone: None, .. })
}

/// It worked.
pub fn came(nova: &Nova) -> bool {
    matches!(nova.see::<Devices>().step, Step::Came(..))
}

/// The step that is open.
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let it = nova.see::<Devices>();
    // What is to be done, or the question itself: no line under it explains the buttons.
    let name = match &it.step {
        Step::No | Step::Came(..) => String::new(),
        Step::Join { .. } => "I have a code".into(),
        Step::Offer { phone: Some(_), .. } => "Scan this with your phone".into(),
        _ => "On the other computer, go to Connections, Add a computer, I have a code".into(),
    };
    ui!(retain doc, at =>
        <div>
            for name in Some(&name).filter(|name| !name.is_empty()).into_iter(), key = name.clone() {
                <div class="connect" role="group" aria-label={name}>
                    <p class="connect-whose">{name}</p>
                    match &it.step {
                        Step::Offer { made: None, .. } => <p class="connect-words" role="status">"Loading"</p>,
                        Step::Offer { made: Some(made), phone: Some(it), .. } => <div>{|doc: &mut Document, at| scans(doc, at, it, made.digits())}</div>,
                        Step::Offer { made: Some(made), words: Lead::Is(words), .. } => <div>{|doc: &mut Document, at| reads(doc, at, Some(words.text()), made.digits())}</div>,
                        Step::Offer { made: Some(made), words: Lead::Comes, .. } => <div>{|doc: &mut Document, at| reads(doc, at, None, made.digits())}</div>,
                        Step::Offer { made: Some(made), .. } => <div>{|doc: &mut Document, at| offers(doc, at, made.link(), made.digits())}</div>,
                        #[cfg(test)]
                        Step::Sample => <div>{|doc: &mut Document, at| reads(doc, at, Some("able baby cable dad"), "000000")}</div>,
                        Step::Join { busy } => <div>{|doc: &mut Document, at| joins(doc, at, *busy, it.trouble.as_deref())}</div>,
                        Step::No | Step::Came(..) => {}
                    }
                </div>
            }
            if let Step::Came(id, what) = &it.step { <p class="device-came" role="status"><i:check/><span>{format!("{} is connected", who(nova, *id, what))}</span></p> }
            if let Some(why) = it.trouble.as_ref().filter(|_| !matches!(it.step, Step::Join { .. })) { <p class="connect-came wrong device-trouble" role="alert">{why}</p> }
        </div>
    )
}

/// What the one that came is called, as far as it said so.
fn who(nova: &Nova, id: EndpointId, what: &str) -> String {
    let (d, road) = (&nova.desk, id.to_string());
    let computer = d.own_computers().into_iter().find(|(_, it)| it.road == Some(&road)).map(|(at, _)| d.nick(at));
    computer
        .filter(|it| !it.is_empty())
        .unwrap_or_else(|| nova_desk::connected::called(d, *id.as_bytes()).unwrap_or(what).into())
}

/// The link, where the words stand in its place: for who wants to send it after all.
pub fn link_aside(nova: &Nova) -> Option<String> {
    let Step::Offer { made: Some(made), words, phone: None, .. } = &nova.see::<Devices>().step else { return None };
    (!matches!(words, Lead::No)).then(|| made.link().into())
}

/// Read from this screen and typed at the other.
fn reads(doc: &mut Document, at: NodeId, words: Option<&str>, digits: &str) -> NodeId {
    ui!(retain doc, at =>
        <div class="device">
            if let Some(words) = words {
                <p id="device-words" class="device-digits device-words" role="text" aria-label={format!("Words {words}")}>{words}</p>
            } else {
                <p class="device-digits device-words" aria-hidden="true">"\u{a0}"</p>
            }
            <div>{|doc: &mut Document, at| six(doc, at, "device", digits)}</div>
        </div>
    )
}

fn offers(doc: &mut Document, at: NodeId, link: &str, digits: &str) -> NodeId {
    ui!(retain doc, at => <div class="device"><div>{|doc: &mut Document, at| invites(doc, at, "device", link, digits)}</div></div>)
}

/// The camera takes the link, the person the digits.
fn scans(doc: &mut Document, at: NodeId, it: &Squares, digits: &str) -> NodeId {
    // Whole points for each square, so that no edge is grey.
    let side = it.many * 4;
    ui!(retain doc, at =>
        <div class="device">
            <div id="device-squares" class="device-squares" role="img" aria-label="QR code for your phone" style={format!("width: {side}px; height: {side}px")}>
                <svg viewBox={format!("0 0 {0} {0}", it.many)} aria-hidden="true"><path d={it.dark.clone()}/></svg>
            </div>
            <div>{|doc: &mut Document, at| six(doc, at, "device", digits)}</div>
            <div class="centre-ways"><button id="device-cancel" class="act bare need-quiet" on:click={press(|n| step(n, Step::No))}>"Cancel"</button></div>
        </div>
    )
}

fn six(doc: &mut Document, at: NodeId, of: &str, digits: &str) -> NodeId {
    let spoken = digits.chars().map(String::from).collect::<Vec<_>>().join(" ");
    let (left, right) = digits.split_at_checked(3).unwrap_or((digits, ""));
    ui!(retain doc, at => <p id={format!("{of}-digits")} class={format!("{of}-digits")} role="text" aria-label={format!("Digits {spoken}")}><span>{left}</span><span>{right}</span></p>)
}

/// The two are apart, so that they can go two ways: the link by mail, the digits by voice. `of`: what they belong to, for
/// their names.
pub fn invites(doc: &mut Document, at: NodeId, of: &str, link: &str, digits: &str) -> NodeId {
    let copy = link.to_owned();
    ui!(retain doc, at =>
        <div class={format!("{of}-both")}>
            <button id={format!("{of}-link")} class="types copies" aria-label="Copy link" on:click={press(move |n| copies(n, copy.clone()))}><span class="fades">{link}</span><b>"Copy"</b></button>
            <div>{|doc: &mut Document, at| six(doc, at, of, digits)}</div>
        </div>
    )
}

fn fields(doc: &Document) -> (String, String) {
    let of = |id| doc.get_element_by_id(id).map(|field| doc.input_value(field).to_owned()).unwrap_or_default();
    (of(LINK), of(DIGITS))
}

/// The whole link or the fourth word leads on to the digits, and the sixth of them connects: there is nothing left to press.
fn fills(doc: &mut Document) {
    let (link, digits) = fields(doc);
    let whole = leads(&link);
    if whole && digits.is_empty() {
        focus(doc, DIGITS);
    } else if whole && digits.chars().filter(char::is_ascii_digit).count() == 6 {
        typed(doc);
    }
}

/// A word that is none is named while one still looks at it, and what was said before is over.
fn spells(doc: &mut Document) {
    let no = wrong(&fields(doc).0);
    hand(doc, move |n| {
        if matches!(n.see::<Devices>().step, Step::Join { busy: false }) && n.see::<Devices>().trouble != no {
            n.my::<Devices>().trouble = no;
        }
    });
    fills(doc);
}

/// What stands in both fields, for the engine. Whoever is at the link still has the digits to fill in.
fn typed(doc: &mut Document) {
    let (link, digits) = fields(doc);
    if digits.is_empty() && doc.focused() == doc.get_element_by_id(LINK) {
        focus(doc, DIGITS);
    } else {
        hand(doc, move |n| connect(n, &link, &digits));
    }
}

/// `no`: why it did not go. It stands over the fields.
fn joins(doc: &mut Document, at: NodeId, busy: bool, no: Option<&str>) -> NodeId {
    let keys = |doc: &mut Document, ev: &mut Event| {
        ends(doc, ev, |n, text| if text.is_some() { n.later(|doc, _| typed(doc)) } else { step(n, Step::No) })
    };
    ui!(retain doc, at =>
        <div class="device">
            <p class="connect-words">"On your other computer, go to Connections and click Add a computer. You can use its agents and services here while it's online."</p>
            if let Some(why) = no { <p class="connect-came wrong device-trouble" role="alert">{why}</p> }
            <input id={LINK} class="types centre-entry" type="text" autocomplete="off" placeholder="Four words or link" aria-label="Four words or link" on:input={move |doc: &mut Document, _: &mut Event| spells(doc)} on:keydown={move |doc: &mut Document, ev: &mut Event| keys(doc, ev)}/>
            <input id={DIGITS} class="types centre-entry" type="text" autocomplete="off" placeholder="Six-digit code" aria-label="Six-digit code" on:input={move |doc: &mut Document, _: &mut Event| fills(doc)} on:keydown={move |doc: &mut Document, ev: &mut Event| keys(doc, ev)}/>
            <div class="centre-ways">
                <button id="device-connect" class="act main" disabled={busy} on:click={move |doc: &mut Document, _: &mut Event| typed(doc)}>{if busy { "Connecting" } else { "Connect" }}</button>
                <button id="device-cancel" class="act bare need-quiet" on:click={press(|n| step(n, Step::No))}>"Cancel"</button>
            </div>
        </div>
    )
}

/// In the second line of a phone or another computer. `road`: its key in letters.
pub fn removes(doc: &mut Document, at: NodeId, nova: &Nova, road: &str) -> NodeId {
    let it = nova.see::<Devices>();
    // Also one that this engine knows no more, and of which something still stands here.
    let id = road.parse::<EndpointId>().ok();
    let sure = id.is_some() && it.sure == id;
    let keeps = crate::pages::crossing::keeps(nova, road);
    ui!(retain doc, at =>
        <div class="centre-ways">
            if let Some(keeps) = &keeps { <p class="connected-when device-keeps">{keeps}</p> }
            if let Some(id) = id {
                <button data-does="remove" class="act bare need-quiet" class:device-sure={sure} on:click={press(move |n| remove(n, id))}>
                    {if sure { "Confirm removal" } else { "Remove" }}
                </button>
            }
        </div>
    )
}
