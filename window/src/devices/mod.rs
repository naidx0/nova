//! The other computers and phones: who may use this one, which ones this window uses, and how one is added. The keys and
//! the way between them are the engine's (`nova-road`). It stands in the list "Connected".
//!
//! The digits are shown or typed, never written down: they go with the list, with Cancel, and when their time is over.

use std::future::Future;
use std::io;

use nova_desk::{HERE, Reach};
use nova_model::{Get, Got, No, Up};
use nova_road::{Control, DEVICE_CODE, EndpointId, Invitation, Peer};
use stencil_ui::{Document, Event, NodeId, ScrollBlock, ui};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::oneshot::{Receiver, channel};

use crate::areas::Area;
use crate::control;
use crate::engine::Talk;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{drawn, ends, focus, hand, press, soon};
use crate::rooms;

#[cfg(test)]
pub mod tests;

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
    Offer { made: Option<Invitation>, until: f64, before: Vec<EndpointId>, phone: Option<Squares> },
    /// Those that another computer shows are typed here.
    Join { busy: bool },
    /// One just came in this way. Whether it may use this computer too: its road and its name.
    Both { road: String, name: String, busy: bool },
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
    /// The next press removes this one.
    sure: Option<EndpointId>,
    /// Counts the steps. An answer to one that is over is not for the next.
    count: u64,
    next_look: f64,
    /// Done when the last thing about digits is.
    digits: Option<Receiver<()>>,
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
        Ok(peers) => heard(nova, peers),
        // Its key waits for the person.
        Err(why) if why.kind() == io::ErrorKind::ResourceBusy => {
            nova.my::<Devices>().trouble = Some(why.to_string());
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
    if let Step::Offer { before, .. } = &it.step
        && it.peers.iter().any(|p| p.incoming && !before.contains(&p.id))
    {
        step(nova, Step::No);
    }
    roads(nova);
}

/// One talk for each computer that this window may use, and none for the others.
fn roads(nova: &mut Nova) {
    let Ok(control) = Control::of(&nova.data) else { return };
    let mine: Vec<_> = nova.see::<Devices>().peers.iter().filter(|p| p.outgoing).map(|p| p.id).collect();
    for road in nova.roads() {
        if road != HERE && !mine.iter().any(|id| id.to_string() == road) {
            nova.unlink(&road);
        }
    }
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

/// `phone`: the page that a phone is sent to. Without one it is for another computer.
pub fn offer(nova: &mut Nova, phone: Option<String>) {
    control::connected::only_devices(nova);
    let before = nova.see::<Devices>().peers.iter().filter(|p| p.incoming).map(|p| p.id).collect();
    step(
        nova,
        Step::Offer {
            made: None,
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
                    // It is there to be sent, so nobody has to press for that. A phone reads it from the screen.
                    let link = squares.is_none().then(|| new.link().to_owned());
                    if let Step::Offer { made, until, phone, .. } = &mut it.step {
                        (*made, *until, *phone) = (Some(new), clock + DEVICE_CODE.as_secs_f64(), squares);
                    }
                    it.next_look = clock + LOOK;
                    if let Some(link) = link {
                        copies(nova, link);
                    }
                    shows(nova);
                }
                Err(why) => {
                    step(nova, Step::No);
                    nova.my::<Devices>().trouble = Some(why.to_string());
                }
            }
        },
    );
}

fn copies(nova: &mut Nova, link: String) {
    nova.copy(link);
    nova.tell("Copied. Give the digits another way.");
}

pub fn join(nova: &mut Nova) {
    control::connected::only_devices(nova);
    step(nova, Step::Join { busy: false });
    nova.focus_on(LINK, None);
}

/// With a link and six digits in their places.
fn connect(nova: &mut Nova, link: &str, digits: &str) {
    let it = nova.my::<Devices>();
    let Step::Join { busy } = &mut it.step else { return };
    if *busy {
        return;
    }
    let link = link.trim().to_owned();
    // As they are shown, and as people write them.
    let six: String = digits.chars().filter(|c| !c.is_whitespace()).collect();
    if !link.starts_with("nova://join/") || six.len() != 6 || !six.bytes().all(|b| b.is_ascii_digit()) {
        it.trouble = Some("It takes the whole link and all six digits.".into());
        return;
    }
    (*busy, it.trouble) = (true, None);
    let count = it.count;
    ask(
        nova,
        |c| async move { c.pair(&link, &six).await },
        move |nova, answer| {
            // One that came in counts, also when nobody waits for it any longer.
            let waits = nova.see::<Devices>().count == count;
            match answer {
                Ok(id) => {
                    rooms::joined(nova, id);
                    if waits {
                        step(nova, Step::No);
                    }
                    look(nova);
                }
                Err(why) if waits => {
                    let it = nova.my::<Devices>();
                    (it.step, it.trouble) = (Step::Join { busy: false }, Some(why.to_string()));
                    control::itself::fill(nova, DIGITS, "");
                    nova.focus_on(DIGITS, None);
                }
                Err(_) => {}
            }
        },
    );
}

/// A computer came in. It is the person's own, so mostly they want both on both, but that lets it do everything here, and a
/// link can come from anybody: so it is asked.
pub fn both(nova: &mut Nova, road: &str) {
    let known = nova.see::<Devices>().peers.iter().any(|p| p.incoming && p.id.to_string() == road);
    let name = nova.desk.computer_at(road).map(|it| it.name.to_owned());
    if let Some(name) = name.filter(|_| !known && control::connected::in_front(nova)) {
        step(nova, Step::Both { road: road.into(), name, busy: false });
    }
}

/// It gets a link and digits of its own from here, on the line that is there already.
fn lets(nova: &mut Nova) {
    let Step::Both { road, busy, .. } = &mut nova.my::<Devices>().step else { return };
    if std::mem::replace(busy, true) {
        return;
    }
    let road = road.clone();
    in_turn(
        nova,
        |c| async move { c.invite().await },
        move |nova, answer| match answer {
            Ok(made) => {
                let get = Get::Join { link: made.link().into(), digits: made.digits().into() };
                nova.ask_road(&road, Up::Get { id: MINE + 1, get });
            }
            Err(why) => fails(nova, why.to_string()),
        },
    );
}

/// What the other computer came to.
pub fn hear(nova: &mut Nova, got: Result<Got, No>) {
    match got {
        Ok(_) => {
            if matches!(nova.see::<Devices>().step, Step::Both { .. }) {
                step(nova, Step::No);
            }
            look(nova);
        }
        Err(no) => {
            // Nobody used these digits.
            cancel(nova);
            fails(nova, no.words);
        }
    }
}

fn fails(nova: &mut Nova, why: String) {
    let it = nova.my::<Devices>();
    if let Step::Both { busy, .. } = &mut it.step {
        (*busy, it.trouble) = (false, Some(why));
    }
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
                n.my::<Devices>().trouble =
                    Some("The digits were good for ten minutes. Add a device again for new ones.".into());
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

/// The step that is open, under the rows of "Connected".
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let it = nova.see::<Devices>();
    // What is to be done, or the question itself: no line under it explains the buttons.
    let name = match &it.step {
        Step::No => String::new(),
        Step::Join { .. } => "I have a link".into(),
        Step::Both { name, .. } => format!("Can {name} use this computer, too?"),
        Step::Offer { phone: Some(_), .. } => "Point the camera of your phone here".into(),
        _ => "On the other computer: Connections, I have a link".into(),
    };
    ui!(retain doc, at =>
        <div>
            for name in Some(&name).filter(|name| !name.is_empty()).into_iter(), key = name.clone() {
                <div class="connect" role="group" aria-label={name}>
                    <p class="connect-whose">{name}</p>
                    match &it.step {
                        Step::Offer { made: None, .. } => <p class="connect-words" role="status">"One moment"</p>,
                        Step::Offer { made: Some(made), phone: Some(it), .. } => <div>{|doc: &mut Document, at| scans(doc, at, it, made.digits())}</div>,
                        Step::Offer { made: Some(made), .. } => <div>{|doc: &mut Document, at| offers(doc, at, made.link(), made.digits())}</div>,
                        #[cfg(test)]
                        Step::Sample => <div>{|doc: &mut Document, at| offers(doc, at, &tests::link(), "000000")}</div>,
                        Step::Join { busy } => <div>{|doc: &mut Document, at| joins(doc, at, *busy, it.trouble.as_deref())}</div>,
                        Step::Both { busy, .. } => <div class="device">
                            <div class="centre-ways">
                                <button id="device-both" class="act main" disabled={*busy} on:click={press(lets)}>{if *busy { "Connecting" } else { "Yes, both ways" }}</button>
                                <button id="device-one" class="act bare need-quiet" on:click={press(|n| step(n, Step::No))}>"No"</button>
                            </div>
                        </div>,
                        Step::No => {}
                    }
                </div>
            }
            if let Some(why) = it.trouble.as_ref().filter(|_| !matches!(it.step, Step::Join { .. })) { <p class="connect-came wrong device-trouble" role="alert">{why}</p> }
        </div>
    )
}

fn offers(doc: &mut Document, at: NodeId, link: &str, digits: &str) -> NodeId {
    ui!(retain doc, at =>
        <div class="device">
            <div>{|doc: &mut Document, at| invites(doc, at, "device", link, digits)}</div>
            <div class="centre-ways"><button id="device-cancel" class="act bare need-quiet" on:click={press(|n| step(n, Step::No))}>"Cancel"</button></div>
        </div>
    )
}

/// The camera takes the link, the person the digits.
fn scans(doc: &mut Document, at: NodeId, it: &Squares, digits: &str) -> NodeId {
    // Whole points for each square, so that no edge is grey.
    let side = it.many * 4;
    ui!(retain doc, at =>
        <div class="device">
            <div id="device-squares" class="device-squares" role="img" aria-label="The link for the camera of a phone" style={format!("width: {side}px; height: {side}px")}>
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
            <button id={format!("{of}-link")} class="types copies" aria-label="Copy the link" on:click={press(move |n| copies(n, copy.clone()))}><span class="fades">{link}</span><b>"Copy"</b></button>
            <div>{|doc: &mut Document, at| six(doc, at, of, digits)}</div>
        </div>
    )
}

fn fields(doc: &Document) -> (String, String) {
    let of = |id| doc.get_element_by_id(id).map(|field| doc.input_value(field).to_owned()).unwrap_or_default();
    (of(LINK), of(DIGITS))
}

/// The whole link leads on to the digits, and the sixth of them connects: there is nothing left to press.
fn fills(doc: &mut Document) {
    let (link, digits) = fields(doc);
    let whole = link.trim().strip_prefix("nova://join/#").is_some_and(|it| it.len() == 97);
    if whole && digits.is_empty() {
        focus(doc, DIGITS);
    } else if whole && digits.chars().filter(char::is_ascii_digit).count() == 6 {
        typed(doc);
    }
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
            if let Some(why) = no { <p class="connect-came wrong device-trouble" role="alert">{why}</p> }
            <input id={LINK} class="types centre-entry" type="text" autocomplete="off" placeholder="The link" aria-label="The link" on:input={move |doc: &mut Document, _: &mut Event| fills(doc)} on:keydown={move |doc: &mut Document, ev: &mut Event| keys(doc, ev)}/>
            <input id={DIGITS} class="types centre-entry" type="text" autocomplete="off" placeholder="The six digits" aria-label="The six digits" on:input={move |doc: &mut Document, _: &mut Event| fills(doc)} on:keydown={move |doc: &mut Document, ev: &mut Event| keys(doc, ev)}/>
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
    ui!(retain doc, at =>
        <div class="centre-ways">
            if let Some(id) = id {
                <button data-does="remove" class="act bare need-quiet" class:device-sure={sure} on:click={press(move |n| remove(n, id))}>
                    {if sure { "Remove it now" } else { "Remove" }}
                </button>
            }
        </div>
    )
}
