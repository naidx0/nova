//! The browser owns the store and draws. The same link and desk as on a computer do the work.
use crate::{
    Browser,
    browser::is_cut,
    dispatch::{Wake, dispatch},
    tab,
    wire::gone,
};
use iroh::{Endpoint, RelayMode, RelayUrl, endpoint::presets};
use js_sys::{Date, Map, Uint8Array};
use n0_future::time::sleep;
use nova_desk::{Desk, Out, Reach, Show, through::Then};
use nova_link::{Later, Road, Stream};
use nova_model::{Act, Down, Up, rooms::DoRoom};
use rand::{RngExt, rand_core::UnwrapErr, rngs::SysRng};
use serde_json::json;
use std::{future::pending, io, rc::Rc, time::Duration};
use tokio::sync::{Notify, mpsc, watch};
use wasm_bindgen::prelude::*;
use zeroize::Zeroizing;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = globalThis, js_name = novaKeep)]
    async fn keep(name: &str, bytes: Option<Uint8Array>) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = globalThis, js_name = novaView)]
    fn show(view: &str);
    #[wasm_bindgen(js_namespace = globalThis, js_name = novaFailed)]
    fn failed();
    #[wasm_bindgen(js_namespace = globalThis, js_name = novaLeft)]
    fn left();
}

impl Road for Browser {
    fn welcome_in(&self) -> std::time::Duration {
        crate::dial::WELCOME
    }

    fn patience(&self) -> std::time::Duration {
        crate::dial::PATIENCE
    }

    fn gone(&self) -> Later<'_, ()> {
        Box::pin(Browser::gone(self))
    }

    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async move {
            let (from, to) = self.streams().await?;
            Ok(Box::new(tokio::io::join(from, to)) as Box<dyn Stream>)
        })
    }
}

/// Not `gone`: the line had no part in it.
fn unkept(_: JsValue) -> io::Error {
    io::Error::other("Nova could not keep this on the phone.")
}

async fn device(bytes: &[u8]) -> io::Result<()> {
    keep("device", Some(Uint8Array::from(bytes))).await.map(drop).map_err(unkept)
}

const PAGE: &str = "last-page";

async fn piece(name: String, bytes: Option<Vec<u8>>) -> io::Result<()> {
    keep(&format!("desk/{name}"), bytes.as_deref().map(Uint8Array::from)).await.map(drop).map_err(unkept)
}

#[wasm_bindgen]
pub struct Tab {
    input: mpsc::Sender<(u32, String)>,
    drawn: Rc<Notify>,
    attention: watch::Sender<(u32, bool)>,
    small: mpsc::UnboundedSender<String>,
    place: mpsc::UnboundedSender<Place>,
}

#[wasm_bindgen]
impl Tab {
    pub fn press(&self, serial: u32, command: String) -> bool {
        self.input.try_send((serial, command)).is_ok()
    }

    pub fn attention(&self, wake: u32, reading: bool) {
        self.attention.send_replace((wake, reading));
    }

    /// Not in the line of the box: whoever types does not wait for a picture.
    pub fn small(&self, files: String) {
        _ = self.small.send(files);
    }

    /// Whether somebody reads further up in this talk and not at its end, or has a finger or a choice of words in it.
    /// `rests`: from where on the steps stand once nobody does, as the page had it from `over`.
    pub fn place(&self, thread: String, above: bool, held: bool, rests: Option<f64>) {
        _ = self.place.send((thread, above, held, rests));
    }

    pub fn drawn(&self) {
        self.drawn.notify_one();
    }
}

fn now() -> i64 {
    Date::now() as i64
}

#[wasm_bindgen]
pub async fn begin(
    saved: Option<Uint8Array>,
    parts: Map,
    link: String,
    digits: String,
    relay: Option<String>,
    name: String,
    // The page and this can be of two versions for a while after an update. Nothing: it is one from before.
    splices: Option<bool>,
) -> Result<Tab, JsValue> {
    let digits = Zeroizing::new(digits);
    let link = Zeroizing::new(link);
    let mode = match relay {
        None => RelayMode::Default,
        Some(url) => RelayMode::Custom(url.parse::<RelayUrl>().map_err(|_| JsValue::NULL)?.into()),
    };
    let request = if link.is_empty() && digits.is_empty() { None } else { Some((link.as_str(), digits.as_str())) };
    let slot = saved.map(|bytes| {
        let copy = Zeroizing::new(bytes.to_vec());
        bytes.fill(0, 0, bytes.length());
        copy
    });
    let builder = Endpoint::builder(presets::Minimal);
    let road = Browser::open(builder, mode, slot.as_ref().map(|s| s.as_slice()), request, device)
        .await
        .map_err(|error| if is_cut(&error) { JsValue::from_str("cut") } else { JsValue::NULL })?;
    drop((link, digits, slot));
    let mut pieces = Vec::new();
    let mut page = Vec::new();
    for entry in parts.entries() {
        let pair = entry?.dyn_into::<js_sys::Array>()?;
        let name = pair.get(0).as_string().ok_or(JsValue::NULL)?;
        let bytes = pair.get(1).dyn_into::<Uint8Array>()?;
        if name == PAGE {
            page = bytes.to_vec();
        } else {
            pieces.push((name, bytes.to_vec()));
        }
        bytes.fill(0, 0, bytes.length());
    }
    let mut desk = Desk::open(pieces, now(), UnwrapErr(SysRng).random());
    desk.called(&name);
    desk.focus(false);
    desk.finishes_no_words();
    desk.asks_for_less();
    desk.link("web");
    let (input, actions) = mpsc::channel(1);
    let drawn = Rc::new(Notify::new());
    let (attention, front) = watch::channel((0, false));
    let (small, sights) = mpsc::unbounded_channel();
    let (place, places) = mpsc::unbounded_channel();
    let tab = Tab { input, drawn: drawn.clone(), attention, small, place };
    let events = TabEvents { actions, drawn, front, sights, places };
    wasm_bindgen_futures::spawn_local(async move {
        if run(road, desk, events, page, &name, splices == Some(true)).await.is_err() {
            failed()
        }
    });
    Ok(tab)
}

/// Until then. Nothing: never.
async fn later(due: Option<i64>) {
    match due {
        Some(due) => sleep(Duration::from_millis((due - now()).clamp(1, 60_000) as u64)).await,
        None => pending().await,
    }
}

/// The talk, and what `Tab::place` says of it.
type Place = (String, bool, bool, Option<f64>);

struct TabEvents {
    actions: mpsc::Receiver<(u32, String)>,
    drawn: Rc<Notify>,
    front: watch::Receiver<(u32, bool)>,
    sights: mpsc::UnboundedReceiver<String>,
    places: mpsc::UnboundedReceiver<Place>,
}

async fn run(
    road: Browser,
    mut desk: Desk,
    events: TabEvents,
    mut page: Vec<u8>,
    name: &str,
    splices: bool,
) -> io::Result<()> {
    let TabEvents { mut actions, drawn, mut front, mut sights, mut places } = events;
    let look = std::sync::Arc::new(Notify::new());
    let (up, mut down) = nova_link::connect_to(road.clone(), name, look.clone());
    let looks = || {
        road.looks();
        look.notify_waiters();
    };
    let mut woken = 0;
    let mut ack = 0;
    let mut inbox = tab::Inbox::default();
    let (mut shown, mut last) = (None, tab::Pictures::default());
    let (mut goes, mut over) = (false, None);
    let mut draft = tab::Draft::default();
    let mut copy = tab::Reading::default();
    let mut prints = tab::Prints::default();
    let mut small = tab::Small::default();
    let mut leaving = None;
    let mut wake = Wake::default();
    // Before any talk is opened.
    up.send((None, Up::Prints(false))).map_err(gone)?;
    let mut note = dispatch(desk.take(), desk.host_on("web"), &up, piece).await?;
    let mut waiting = false;
    let mut changed = true;
    'visit: loop {
        // The page can be suspended. Keep applying and saving every word, but never queue full histories.
        if changed && !waiting {
            draft.shown(&desk);
            let (mut view, changed_page) = tab::with_saved(&desk, &mut last, &mut page);
            view.rest.insert("leaving".into(), json!(leaving.is_some()));
            over = inbox.turn(&desk);
            view.rest.insert("inbox".into(), json!(inbox.view(&desk)));
            view.rest.insert("prints".into(), prints.view());
            if changed_page && piece(PAGE.into(), Some(page.clone())).await.is_err() {
                note.get_or_insert_with(|| "Nova could not save a copy for offline reading.".into());
            }
            show(
                &json!({"ack":ack, "awake":wake.heard, "view":tab::news(&mut shown, view, splices), "goes":std::mem::take(&mut goes),
                    "note":note.take(), "copy":copy.take(&desk), "small":small.take()})
                .to_string(),
            );
            waiting = true;
            changed = false;
        }
        tokio::select! {
            () = drawn.notified(), if waiting => {
                waiting = false;
                continue;
            }
            next = actions.recv() => {
                let Some((serial, message)) = next else {return Ok(())};
                desk.time(now());
                if serial != ack + 1 {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                // A second device may have answered while this one was drawing.
                if leaving.is_none() && !tab::act(&mut desk, &message) && !prints.act(&desk, &message) && !draft.finish(&mut desk, &message) {
                    if let Some(then) = inbox.act(&mut desk, &message) {
                        goes = then == Then::Goes;
                        note = match then {
                            Then::Say(words) => Some(words.into()),
                            Then::SignIn(_) => Some("Now sign in on the computer that has this service.".into()),
                            _ => note,
                        };
                    } else if let Some(get) = copy.ask(&desk, &message) {
                        up.send((desk.host_on("web"), get)).map_err(gone)?;
                    } else if let Some(reach) = tab::leave(&mut desk, &message) {
                        if reach != Reach::Here {
                            break 'visit;
                        }
                    } else {
                        let over = inbox.is_over(&desk, &message);
                        note = Some(if over { nova_desk::words::ANSWERED } else { tab::declined(&message) }.into());
                    }
                }
                ack = serial;
                // Whoever presses something there wants to see that computer.
                looks();
            }
            next = down.recv() => {
                desk.time(now());
                let next = next.ok_or_else(||gone(()))?;
                if let Down::Welcome { host, .. } = &next
                    && desk.host_on("web").is_some_and(|old| old != host.id)
                {
                    // The link discarded these questions along with the old computer's work.
                    wake = Wake::default();
                    copy = tab::Reading::default();
                    prints = tab::Prints::default();
                    small = tab::Small::default();
                    leaving = None;
                }
                if matches!(&next, Down::Done {id, ..} if Some(*id) == leaving) || matches!(next, Down::Bye { .. }) {
                    leaving = None;
                }
                if !wake.heard(&next) && !copy.hear(&next) && !prints.hear(&next) && !small.hear(&next) {
                    desk.hear("web", next);
                }
            }
            () = later(desk.due().into_iter().chain(over).min()) => desk.time(now()),
            Some(files) = sights.recv() => { small.act(&desk, &files); }
            Some((thread, above, held, rests)) = places.recv() => {
                if let Ok(thread) = thread.parse() {
                    tab::reads(&mut desk, nova_model::ThingId(thread), above, held, rests);
                }
            }
            state = front.changed() => {
                if state.is_err() {return Ok(())}
                desk.time(now());
            }
        }
        let (wanted, reading) = *front.borrow_and_update();
        if std::mem::replace(&mut woken, wanted) != wanted {
            looks();
        }
        desk.wall(-(Date::new_0().get_timezone_offset() as i64) * 60_000);
        desk.focus(reading && wanted == wake.heard);
        inbox.asks(&mut desk);
        let outputs = tab::takes(&mut desk);
        for out in &outputs {
            match out {
                Out::Show(Show::Left(road)) if road == "web" => break 'visit,
                Out::Say { up: Up::Do(it), .. } if matches!(it.act, Act::Room(DoRoom::Leave { .. })) => {
                    leaving = Some(it.id);
                }
                _ => {}
            }
        }
        let host = desk.host_on("web");
        note = dispatch(outputs, host, &up, piece).await?.or(note);
        for ask in prints.asks(&desk, reading).into_iter().chain(small.ask()).chain(copy.then()) {
            up.send((host, ask)).map_err(gone)?;
        }
        if let Some(check) = wake.ask(wanted) {
            up.send((host, check)).map_err(gone)?;
        }
        changed = true;
    }
    left();
    Ok(())
}
