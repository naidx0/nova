//! The phone has one desk. Each computer speaks to it over its own road.
mod failure;
mod ffi;
mod frames;
mod photos;
mod preview;
mod sign;
mod store;
#[allow(dead_code, unused_imports)]
#[path = "../../nova-road/src/tab.rs"]
mod tab;

use iroh::{Endpoint, RelayMode, RelayUrl, endpoint::presets};
use nova_desk::{Desk, Out, Reach, Show};
use nova_model::{Answer, AskId, AskState, Down, HostId, ThingId, Up};
use nova_road::{Device, Identity, KeyStore, Road};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{Notify, mpsc};
use zeroize::Zeroizing;

type Command = (u64, Zeroizing<String>);
type Sender = mpsc::UnboundedSender<(Option<HostId>, Up)>;

pub struct Phone {
    input: Option<mpsc::Sender<Command>>,
    drawn: Arc<Notify>,
    accepted: Arc<AtomicU64>,
    previewing: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Phone {
    pub fn open(
        root: PathBuf,
        relay: Option<String>,
        keys: Arc<dyn KeyStore>,
        show: impl Fn(&str) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let custom = relay.map(|url| url.parse::<RelayUrl>().map_err(|_| io::ErrorKind::InvalidInput)).transpose()?;
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let (input, actions) = mpsc::channel(16);
        let drawn = Arc::new(Notify::new());
        let ready = drawn.clone();
        let accepted = Arc::new(AtomicU64::default());
        let latest = accepted.clone();
        let previewing = Arc::new(AtomicBool::default());
        let showing_preview = previewing.clone();
        let worker = thread::Builder::new().name("Nova desk".into()).spawn(move || {
            let result = runtime.block_on(async {
                let identity = Identity::open(keys)?;
                if let Some(frame) = preview::list(&root, &identity)? {
                    showing_preview.store(true, Ordering::Release);
                    show(&frame);
                    ready.notified().await;
                    if actions.is_closed() {
                        return Ok(());
                    }
                }
                let device = match custom {
                    Some(url) => {
                        let builder = Endpoint::builder(presets::Minimal).clear_ip_transports();
                        identity.bind(builder, RelayMode::Custom(url.into())).await?
                    }
                    None => identity.online(RelayMode::Default).await?,
                };
                let live = |text: &str| {
                    showing_preview.store(false, Ordering::Release);
                    show(text);
                };
                let result = run(&root, &device, actions, ready, &live).await;
                device.close().await;
                result
            });
            if result.is_err() {
                show(&failure::terminal(latest.load(Ordering::Acquire)));
            }
        })?;
        Ok(Self { input: Some(input), drawn, accepted, previewing, worker: Some(worker) })
    }

    pub fn press(&self, serial: u64, message: String) -> bool {
        // Lifecycle notifications are harmless. A decode failure must be able
        // to discard the preview and request a complete live projection.
        if self.previewing.load(Ordering::Acquire) {
            match serde_json::from_str::<Local>(&message) {
                Ok(Local::Active { .. }) => {}
                Ok(Local::Resync) => self.drawn.notify_one(),
                _ => return false,
            }
        }
        let Some(slot) = self.input.as_ref().and_then(|tx| tx.try_reserve().ok()) else { return false };
        self.accepted.store(serial, Ordering::Release);
        slot.send((serial, Zeroizing::new(message)));
        true
    }

    pub fn drawn(&self) {
        self.drawn.notify_one()
    }
}

impl Drop for Phone {
    fn drop(&mut self) {
        self.input.take();
        // The UI may close without ever drawing its preview.
        self.drawn.notify_one();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64
}

struct Links {
    up: HashMap<String, Sender>,
    down: mpsc::Sender<(String, Down)>,
    wake: Arc<Notify>,
}

impl Links {
    fn add(&mut self, desk: &mut Desk, name: String, road: Road) {
        if self.up.contains_key(&name) {
            return;
        }
        desk.link(&name);
        let (up, mut down) = nova_link::connect_to(road, "iPhone", self.wake.clone());
        self.up.insert(name.clone(), up);
        let events = self.down.clone();
        tokio::spawn(async move {
            while let Some(event) = down.recv().await {
                if events.send((name.clone(), event)).await.is_err() {
                    break;
                }
            }
        });
    }

    fn flush(&self, desk: &mut Desk, root: &Path, note: &mut Option<String>) -> io::Result<()> {
        for out in tab::takes(desk) {
            match out {
                Out::Keep { name, bytes, now } => store::keep(root, &name, bytes.as_deref(), now)?,
                Out::Say { road, up } => {
                    if let Some(tx) = self.up.get(&road) {
                        tx.send((desk.host_on(&road), up)).map_err(|_| io::ErrorKind::BrokenPipe)?;
                    }
                }
                Out::Show(Show::Note(text)) => *note = Some(text),
                Out::Show(_) => {}
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Local {
    Pair { link: String, digits: String },
    Active { reading: bool },
    Resync,
    StopHome { thread: ThingId },
    RefreshPlans,
    AnswerHome { thread: ThingId, ask: AskId, picks: Vec<u32> },
    Photo { thread: ThingId, data: String },
    File { thread: ThingId, name: String, data: String },
    Detach { thread: ThingId, n: usize, name: String },
    Look(photos::Request),
    Small(photos::Request),
    Send { thread: ThingId },
    Steer { thread: ThingId },
}

fn reach(state: Reach) -> &'static str {
    match state {
        Reach::Here => "Here",
        Reach::Away => "Away",
        Reach::Coming => "Connecting",
    }
}

// Before the first greeting Desk::link uses the road itself as the name.
// Match the actual endpoint, not lookalike names or text in a conversation.
fn computer_name<'a>(name: &'a str, road: Option<&str>) -> &'a str {
    if name.is_empty() || Some(name) == road { "Computer" } else { name }
}

fn projection(desk: &Desk, root: &Path, page: &mut Vec<u8>, inbox: &tab::Inbox) -> io::Result<Value> {
    let (mut view, changed) = tab::with_saved(desk, page);
    if changed {
        store::keep(root, "last-page", Some(page), false)?;
    }
    let front = desk.front().thing();
    view["attachments"] = json!(
        front.into_iter().flat_map(|id| desk.paper(id).files).map(|file| desk.is_called(file)).collect::<Vec<_>>()
    );
    view["uploading"] = json!(front.into_iter().flat_map(|id| desk.gives(id)).collect::<Vec<_>>());
    // Use the same complete list as Home, including sessions open in another tab.
    let needs = view["threads"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| serde_json::from_value(row["id"].clone()).ok())
        .flat_map(|id| tab::home_questions(desk, id))
        .collect();
    view["needs"] = Value::Array(needs);
    view["limits"] = Value::Array(
        desk.plan_limits()
            .into_iter()
            .flat_map(|plan| {
                let sign = plan.computer.as_deref().map(|name| sign::device(name, plan.laptop.unwrap_or_default()));
                plan.limits.into_iter().map(move |limit| {
                    json!({
                        "provider":plan.name, "computer":plan.computer, "laptop":plan.laptop, "deviceSign":sign, "name":limit.name,
                        "percent":limit.percent, "until":limit.until, "nearly":limit.nearly
                    })
                })
            })
            .collect(),
    );
    view["nova"] = json!(desk.nova());
    view["inbox"] = json!(inbox.view(desk));
    // The shared projection also supplies the default and new-work picker labels.
    for c in desk.computers() {
        let label = computer_name(c.name, c.road);
        if label == c.name {
            continue;
        }
        if view["computer"] == c.name {
            view["computer"] = json!(label);
        }
        if view["places"]["computer"] == c.name {
            view["places"]["computer"] = json!(label);
        }
        if let Some(options) = view["places"].get_mut("computers").and_then(Value::as_array_mut) {
            for option in options.iter_mut().filter(|option| option[1] == c.name) {
                option[1] = json!(label);
            }
        }
    }
    let computers = desk.own_computers();
    let current = front.and_then(|id| desk.computer_for(id));
    if let Some(places) = view["places"].as_object_mut() {
        if let Some(c) = &current {
            places.insert("deviceSign".into(), json!(sign::device(c.name, c.laptop)));
        }
        // Distinct computers may share a name. Resolve the workspace by its id.
        if let Some(projects) = places.get_mut("projects").and_then(Value::as_array_mut) {
            for project in projects {
                if let Ok(id) = serde_json::from_value::<nova_model::WorkspaceId>(project["id"].clone())
                    && let Some(host) = desk.host_of(id.0)
                    && let Some((_, c)) = computers.iter().find(|(n, _)| *n == host)
                {
                    project["deviceSign"] = json!(sign::device(c.name, c.laptop));
                }
            }
        }
    }
    view["computers"] = Value::Array(
        computers
            .into_iter()
            .map(|(n, c)| {
                json!({"n":n,"name":computer_name(c.name, c.road),"laptop":c.laptop,
                    "deviceSign":sign::device(c.name,c.laptop),"words":c.words,"reach":reach(c.reach)})
            })
            .collect(),
    );
    if let Some(rows) = view["threads"].as_array_mut() {
        for row in rows {
            if let Ok(id) = serde_json::from_value(row["id"].clone())
                && let Some(c) = desk.computer_for(id)
            {
                if row["state"] == "working" {
                    row["line"] = json!(desk.current_step(id).0);
                }
                row["agent"] = json!(desk.pick_of(id).map(|pick| pick.agent));
                row["computer"] = json!(computer_name(c.name, c.road));
                row["laptop"] = json!(c.laptop);
                row["deviceSign"] = json!(sign::device(c.name, c.laptop));
                row["reach"] = json!(reach(c.reach));
            }
        }
    }
    frames::status(&mut view, current.map(|c| reach(c.reach)));
    Ok(view)
}

async fn run(
    root: &Path,
    device: &Device,
    mut actions: mpsc::Receiver<Command>,
    drawn: Arc<Notify>,
    show: &impl Fn(&str),
) -> io::Result<()> {
    let mut parts = store::open(root)?;
    let mut page =
        parts.iter().position(|(name, _)| name == "last-page").map(|i| parts.swap_remove(i).1).unwrap_or_default();
    let mut seed = [0; 16];
    getrandom::fill(&mut seed).map_err(|_| io::ErrorKind::Other)?;
    let mut desk = Desk::open(parts, now(), seed);
    desk.called("iPhone");
    desk.focus(false);
    let (down, mut events) = mpsc::channel(256);
    let mut incoming = Vec::new();
    let mut links = Links { up: HashMap::new(), down, wake: Arc::default() };
    for peer in device.devices()?.into_iter().filter(|p| p.outgoing) {
        links.add(&mut desk, peer.id.to_string(), device.road(peer.id)?);
    }
    let mut joins = tokio::task::JoinSet::new();
    for id in device.pending()? {
        let device = device.clone();
        joins.spawn(async move { device.resume_pair(id).await.map(|road| (id.to_string(), road)) });
    }
    let mut ack = 0;
    let mut note = None;
    let mut goes = false;
    let mut pictures = photos::Pictures::default();
    let mut frames = frames::Frames::default();
    let mut permission: Option<(ThingId, AskId, u32, Answer)> = None;
    let mut receipt = Value::Null;
    let mut changed = true;
    let mut inbox = tab::Inbox::for_phone();
    let mut draft = tab::Draft::default();
    loop {
        links.flush(&mut desk, root, &mut note)?;
        let until = inbox.turn(&desk);
        pictures.pump(&desk, &links, &frames.shown);
        if (changed || pictures.ready()) && !frames.waiting {
            draft.shown(&desk);
            let mut view = projection(&desk, root, &mut page, &inbox)?;
            // A locally queued answer hides the question before the engine hears it.
            // Only its replay counts, and a different answer from another window never counts.
            if let Some((thread, ask, index, expected)) = &permission
                && let Some(AskState::Answered(actual)) = desk.asked(*thread, *ask)
            {
                if actual == expected {
                    receipt = json!({"thread":thread, "ask":ask, "index":index});
                }
                permission = None;
            }
            view["permissionReceipt"] = receipt.clone();
            let full = frames.full();
            let changes = tab::changes(&mut frames.shown, view);
            let envelope = json!({
                "ack":ack, "paired":!links.up.is_empty(), "pairing":!joins.is_empty(),
                "note":note.take(), "copy":pictures.take(), "goes":std::mem::take(&mut goes), "full":full, "view":changes
            });
            show(&envelope.to_string());
            frames.waiting = true;
            changed = false;
        }
        let delay = desk.due().into_iter().chain(until).min().map_or(60000, |due| (due - now()).clamp(1, 60000));
        tokio::select! {
            ()=drawn.notified(), if frames.waiting => {
                frames.waiting=false;
                continue;
            }
            command=actions.recv()=>{
                let Some((serial,message))=command else {
                    desk.leave();
                    return links.flush(&mut desk,root,&mut note)
                };
                desk.time(now());
                if serial!=ack+1 {return Err(io::ErrorKind::InvalidInput.into());}
                ack=serial;
                match serde_json::from_str::<Local>(&message){
                    Ok(Local::Pair{link,digits}) if joins.is_empty()=>{
                        let device=device.clone();
                        let link=Zeroizing::new(link);
                        let digits=Zeroizing::new(digits);
                        joins.spawn(async move {
                            let road=device.pair(&link,&digits).await?;
                            // pair validated the native link and authenticated this endpoint.
                            let id=link.split_once('#').and_then(|(_,s)|s.split_once('.')).ok_or(io::ErrorKind::InvalidInput)?.0;
                            Ok((id.to_ascii_lowercase(),road))
                        });
                    }
                    Ok(Local::Active{reading})=>desk.focus(reading),
                    Ok(Local::AnswerHome{thread,ask,picks})=>{
                        match tab::answer(&mut desk,thread,ask,&picks) {
                            Some(answer @ (Answer::Allow | Answer::AllowAlways | Answer::Deny)) => {
                                receipt = Value::Null;
                                permission = Some((thread, ask, picks[0], answer));
                            }
                            Some(_) => {}
                            None => note=Some("This question changed. Check it again.".into()),
                        }
                    }
                    Ok(Local::RefreshPlans)=>desk.ask_plans(),
                    Ok(Local::StopHome{thread})=>{
                        if desk.thing(thread).is_none() || !tab::stop_thread(&mut desk,thread) {
                            note=Some("This session changed.".into());
                        }
                    }
                    Ok(Local::Resync)=>frames.resync(),
                    Ok(Local::Photo{thread,data})=>{
                        if let Err(reason)=photos::attach(&mut desk,thread,&data){note=Some(reason.into());}
                    }
                    Ok(Local::File{thread,name,data})=>{
                        if let Err(reason)=photos::file(&mut desk,thread,&name,&data){note=Some(reason.into());}
                    }
                    Ok(Local::Detach{thread,n,name})=>{
                        if let Err(reason)=photos::detach(&mut desk,thread,n,&name){note=Some(reason.into());}
                    }
                    Ok(Local::Small(request))=>pictures.add(request,true),
                    Ok(Local::Look(request))=>pictures.add(request,false),
                    Ok(Local::Send{thread}|Local::Steer{thread}) if desk.gives(thread).next().is_some()=>{
                        note=Some("Wait for the attachment to arrive.".into());
                    }
                    _=>{
                        if !tab::act(&mut desk,&message) && !draft.finish(&mut desk,&message) {
                            use nova_desk::through::Then;
                            match inbox.act(&mut desk,&message) {
                                Some(Then::Goes) => goes = true,
                                Some(Then::Say(words)) => note = Some(words.into()),
                                Some(Then::SignIn(_)) => note = Some("Sign in on the computer that has this service.".into()),
                                None => note = Some(tab::declined(&message).into()),
                                _ => {}
                            }
                        }
                    }
                }
                links.wake.notify_waiters();
            }
            Some(result)=joins.join_next(), if !joins.is_empty()=>{
                desk.time(now());
                match result {
                    Ok(Ok((name,road)))=>links.add(&mut desk,name,road),
                    _=>note=Some("Could not pair. Check the code on your computer.".into()),
                }
            }
            // Drain only what is already queued. Project the transcript once per
            // burst, then give local input a turn even under sustained traffic.
            1..=usize::MAX = events.recv_many(&mut incoming, 32) => {
                desk.time(now());
                for (road, event) in incoming.drain(..) {
                    if !pictures.hear(&road, &event) {
                        desk.hear(&road, event);
                    }
                }
            }
            ()=tokio::time::sleep(Duration::from_millis(delay as u64))=>desk.time(now()),
        }
        changed = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_computer_never_displays_its_road() {
        let root = tempfile::tempdir().unwrap();
        let mut desk = Desk::open(Vec::new(), now(), [1; 16]);
        let road = format!("{:064x}", 42);
        desk.link(&road);
        drop(desk.take());
        let view = projection(&desk, root.path(), &mut vec![], &tab::Inbox::default()).unwrap();
        assert!(view["computers"][0]["name"] == "Computer");
        assert!(view["computer"] == "Computer");
        assert!(view["places"].is_null());
        assert_eq!(computer_name("Studio", Some(&road)), "Studio");
        assert!(!view.to_string().contains(&road));
    }
}
