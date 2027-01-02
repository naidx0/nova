//! Only this computer's window can ask its engine to pair. The remote stream never enters this listener.
use crate::{
    Device, Door, EndpointId, Identity, Invitation, Invited, KeyStore, Peer, RelayMode, Road, SystemStore,
    dial::{JOIN_LIMIT, parse, six},
    exchange::{Unpaired, refused},
    wire::gone,
    words::{self, Teller, Words},
};
use iroh::{Endpoint, endpoint::presets};
use nova_link::{Door as _, Later, Local, Road as _, Stream};
use nova_model::ThingId;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, copy, sink, split},
    sync::{OnceCell, mpsc},
    task::{JoinHandle, JoinSet},
    time::{Instant, sleep, timeout},
};
use zeroize::Zeroizing;

const LIMIT: usize = 4096;
const WAIT: Duration = Duration::from_secs(10);
/// The engine itself is quick, but its key store can wait for a password in a window of the system.
const OPENS: Duration = Duration::from_secs(45);

/// How often somebody who waits for it is told what became of a code.
const LOOKS: Duration = Duration::from_millis(300);
/// The last try can be right and just be under way.
const LAST: Duration = Duration::from_secs(5);

/// What the window says of a key that an older Nova left in the keychain.
pub const CLOSED: &str = "An older version of Nova saved this Mac's key in the keychain, so your other computers can't connect right now. Click Show new link and let macOS open it once. If you don't allow it, you'll have to add all of them again.";

#[derive(Serialize, Deserialize)]
enum Ask {
    Invite,
    Cancel,
    Pair(String, Zeroizing<String>),
    List,
    Remove(EndpointId),
    Connect(EndpointId),
    InviteThread(ThingId),
    Guests,
    /// The answer comes once it is certain that this one is away.
    Gone(EndpointId),
    /// And here when it says that it is awake.
    Calls(EndpointId),
    /// Words that lead to the link that is open. They are good until this line ends.
    Words,
    /// The link to which these words lead.
    Find(Zeroizing<String>),
}

#[derive(Serialize, Deserialize)]
enum Answer {
    Invitation(String, Zeroizing<[u8; 6]>),
    Done,
    Paired(EndpointId),
    List(Vec<Peer>),
    Refused,
    Unavailable,
    Guests(Vec<(EndpointId, ThingId)>),
    /// Its key lies where only the person can open it.
    Closed,
}

impl Answer {
    /// Words, or the link behind them. It goes as an invitation without digits: a window of before reads no new answer.
    fn line(text: &str) -> Self {
        Self::Invitation(text.into(), Default::default())
    }

    fn into_line(self) -> io::Result<Zeroizing<String>> {
        let Self::Invitation(text, _) = self else { return Err(refused(())) };
        Ok(Zeroizing::new(text))
    }
}

impl Answer {
    /// Itself, when it is no no.
    fn well(self) -> io::Result<Self> {
        match self {
            Self::Refused => Err(refused(())),
            Self::Closed => Err(io::Error::new(io::ErrorKind::ResourceBusy, CLOSED)),
            Self::Unavailable => {
                Err(io::Error::other("Couldn't connect to the device, or Nova there couldn't open its keys."))
            }
            answer => Ok(answer),
        }
    }
}

async fn send(stream: &mut dyn Stream, message: impl Serialize) -> io::Result<()> {
    let mut buf = Zeroizing::new(vec![0u8; LIMIT]);
    let bytes = postcard::to_slice(&message, &mut buf).map_err(refused)?;
    stream.write_u16(bytes.len() as u16).await?;
    stream.write_all(bytes).await
}

async fn read<T: DeserializeOwned>(stream: &mut dyn Stream) -> io::Result<T> {
    let n = stream.read_u16().await? as usize;
    if !(1..=LIMIT).contains(&n) {
        return Err(refused(()));
    }
    let mut bytes = Zeroizing::new(vec![0u8; n]);
    stream.read_exact(&mut bytes).await?;
    let (value, rest) = postcard::take_from_bytes(&bytes).map_err(refused)?;
    if !rest.is_empty() {
        return Err(refused(()));
    }
    Ok(value)
}

/// The words of an open code, and the line to the engine that keeps them good.
pub struct Shown {
    text: Zeroizing<String>,
    _line: Box<dyn Stream>,
}

impl Shown {
    pub fn text(&self) -> &str {
        &self.text
    }
}

/// A local handle, safe to clone into another window or runtime. The engine owns the keys.
#[derive(Clone)]
pub struct Control(Local);

impl Control {
    pub fn of(folder: &Path) -> io::Result<Self> {
        Ok(Self(Local::of(&folder.join("road"))?))
    }

    async fn ask(&self, what: Ask) -> io::Result<(Answer, Box<dyn Stream>)> {
        let (answer, pipe) = self.hears(what).await?;
        Ok((answer.well()?, pipe))
    }

    async fn hears(&self, what: Ask) -> io::Result<(Answer, Box<dyn Stream>)> {
        // The other computer has its own time to answer on top.
        let long = if let Ask::Pair(..) = what { OPENS + JOIN_LIMIT } else { OPENS };
        let came = timeout(long, async {
            let mut pipe = self.0.dial().await?;
            send(&mut *pipe, what).await?;
            let answer = read(&mut *pipe).await?;
            io::Result::Ok((answer, pipe))
        });
        came.await.map_err(|_| {
            let words = "No response. If this computer is asking for a password in another window, enter it there and try again.";
            io::Error::new(io::ErrorKind::TimedOut, words)
        })?
    }

    pub async fn invite(&self) -> io::Result<Invitation> {
        self.offer(Ask::Invite).await
    }

    pub async fn invite_thread(&self, thread: ThingId) -> io::Result<Invitation> {
        self.offer(Ask::InviteThread(thread)).await
    }

    async fn offer(&self, request: Ask) -> io::Result<Invitation> {
        let (Answer::Invitation(link, digits), _) = self.ask(request).await? else { return Err(refused(())) };
        Ok(Invitation { link, digits })
    }

    /// The same as [`Self::invite`], and later what became of it. The computer that uses it may be known already, so nobody can
    /// see that in the list.
    pub async fn invite_and_hear(&self) -> io::Result<(Invitation, impl Future<Output = Invited>)> {
        let (Answer::Invitation(link, digits), mut pipe) = self.ask(Ask::Invite).await? else {
            return Err(refused(()));
        };
        let hears = async move {
            match read(&mut *pipe).await {
                Ok(Answer::Paired(id)) => Invited::Used(id),
                Ok(Answer::Refused) => Invited::Spent,
                // Also when the engine is gone, or is an older one that says nothing more here.
                _ => Invited::Gone,
            }
        };
        Ok((Invitation { link, digits }, hears))
    }

    /// Four words that lead to the link of the code that is open now. They are good as long as this is kept.
    pub async fn words(&self) -> io::Result<Shown> {
        let (answer, _line) = self.ask(Ask::Words).await?;
        Ok(Shown { text: answer.into_line()?, _line })
    }

    pub async fn cancel(&self) -> io::Result<()> {
        let (Answer::Done, _) = self.ask(Ask::Cancel).await? else { return Err(refused(())) };
        Ok(())
    }

    /// With the link, or with the words that lead to it. What they lead to is looked at as if somebody had pasted it, and the
    /// digits are proven to the computer in it, which learns nothing from wrong ones.
    pub async fn pair(&self, link: &str, digits: &str) -> io::Result<EndpointId> {
        if Words::read(link).is_ok() {
            six(digits)?;
            let link = self.hears_why(Ask::Find(Zeroizing::new(link.into()))).await?.into_line()?;
            return self.by_link(&link, digits).await;
        }
        self.by_link(link, digits).await
    }

    async fn by_link(&self, link: &str, digits: &str) -> io::Result<EndpointId> {
        parse(link, digits)?;
        match self.hears_why(Ask::Pair(link.into(), Zeroizing::new(digits.into()))).await? {
            Answer::Paired(id) => Ok(id),
            _ => Err(refused(())),
        }
    }

    async fn hears_why(&self, what: Ask) -> io::Result<Answer> {
        let (answer, mut pipe) = self.hears(what).await?;
        match answer.well() {
            Ok(answer) => Ok(answer),
            // Why stands behind the no. An older engine ends the line there, and an older window does not read on.
            Err(error) => Err(match timeout(WAIT, read::<Unpaired>(&mut *pipe)).await {
                Ok(Ok(why)) => why.into(),
                _ => error,
            }),
        }
    }

    pub async fn devices(&self) -> io::Result<Vec<Peer>> {
        let (Answer::List(list), _) = self.ask(Ask::List).await? else { return Err(refused(())) };
        Ok(list)
    }

    pub async fn guests(&self) -> io::Result<Vec<(EndpointId, ThingId)>> {
        let (Answer::Guests(guests), _) = self.ask(Ask::Guests).await? else { return Err(refused(())) };
        Ok(guests)
    }

    pub async fn remove(&self, id: EndpointId) -> io::Result<()> {
        let (Answer::Done, _) = self.ask(Ask::Remove(id)).await? else { return Err(refused(())) };
        Ok(())
    }

    /// Waits for an answer that can take hours: whether it came to that, or this engine cannot look now, as one whose keys are
    /// not open. An error: it ended, or it is an older one that hangs up on this.
    async fn waits(mut pipe: Box<dyn Stream>, what: Ask) -> io::Result<bool> {
        send(&mut *pipe, what).await?;
        Ok(matches!(read(&mut *pipe).await?, Answer::Done))
    }

    pub fn road(&self, id: EndpointId) -> impl nova_link::Road + Clone + use<> {
        Via(self.clone(), id)
    }
}

#[derive(Clone)]
struct Via(Control, EndpointId);
impl nova_link::Road for Via {
    fn welcome_in(&self) -> Duration {
        crate::dial::WELCOME
    }

    fn patience(&self) -> Duration {
        crate::dial::PATIENCE
    }

    fn gone(&self) -> Later<'_, ()> {
        Box::pin(async {
            // While the engine here starts anew, or cannot look, nobody knows anything, and an older one never will.
            let mut rests = 1;
            loop {
                if let Ok(pipe) = self.0.0.dial().await
                    && let Ok(true) = Control::waits(pipe, Ask::Gone(self.1)).await
                {
                    return;
                }
                sleep(Duration::from_secs(rests)).await;
                rests = (rests * 2).min(16);
            }
        })
    }

    fn calls(&self) -> Later<'_, ()> {
        Box::pin(async {
            let Ok(pipe) = self.0.0.dial().await else { return std::future::pending().await };
            if !matches!(Control::waits(pipe, Ask::Calls(self.1)).await, Ok(true)) {
                std::future::pending().await
            }
        })
    }

    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            match self.0.ask(Ask::Connect(self.1)).await {
                Ok((Answer::Done, pipe)) => Ok(pipe),
                Ok(_) => Err(refused(())),
                // The other one took this computer away, and the engine here has heard of it.
                Err(why) if why.kind() == io::ErrorKind::PermissionDenied => Err(crate::wire::no_entry()),
                Err(why) => Err(why),
            }
        })
    }
}

#[derive(Default)]
pub(crate) struct Temporary(Mutex<Option<Zeroizing<Vec<u8>>>>);
impl KeyStore for Temporary {
    fn read(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        Ok(self.0.lock().map_err(gone)?.clone())
    }
    fn replace(&self, bytes: &[u8]) -> io::Result<()> {
        *self.0.lock().map_err(gone)? = Some(Zeroizing::new(bytes.to_vec()));
        Ok(())
    }
}

// The only file is the public name of a slot in the system store. Each data folder owns a different slot.
fn identity(file: &Path, of: &str, pressed: bool) -> io::Result<Identity> {
    let slot = match fs::symlink_metadata(file) {
        Ok(info) if info.is_file() && info.len() == 36 => {
            uuid::Uuid::parse_str(&fs::read_to_string(file)?).map_err(refused)?
        }
        Ok(_) => return Err(refused(())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let id = uuid::Uuid::now_v7();
            let mut out = fs::File::create_new(file)?;
            std::io::Write::write_all(&mut out, id.to_string().as_bytes())?;
            out.sync_all()?;
            id
        }
        Err(error) => return Err(error),
    };
    let folder = file.parent().ok_or_else(|| refused(()))?;
    let store = SystemStore::new(of, &slot.to_string(), folder)?;
    if pressed {
        store.asks()?;
    }
    Identity::in_folder(Arc::new(store), folder)
}

enum Source {
    Store {
        file: PathBuf,
        /// Below which name of the system store.
        of: &'static str,
        /// Only by a relay, never directly.
        relayed: bool,
        relays: RelayMode,
    },
    Pretend,
    Ready(Device),
    /// As a key that only the person can open.
    #[cfg(test)]
    Closed,
}

struct Service {
    source: Source,
    active: OnceCell<Device>,
    door: mpsc::Sender<Door>,
    first: Mutex<Option<(EndpointId, Road)>>,
    opening: Mutex<u64>,
    says: OnceLock<nova_link::Says>,
}

impl Service {
    fn new(source: Source, door: mpsc::Sender<Door>) -> Self {
        let (first, opening) = (Mutex::new(None), Mutex::new(0));
        Self { source, active: OnceCell::new(), door, first, opening, says: OnceLock::new() }
    }
    // Sheet requests can arrive before the key store opens. Transfer cancellation to
    // the device under the same lock, before releasing the worker to register the offer.
    fn cancel(&self) -> io::Result<u64> {
        let mut serial = self.opening.lock().map_err(gone)?;
        *serial = serial.wrapping_add(1);
        if let Some(active) = self.active.get() {
            active.cancel()?;
        }
        Ok(*serial)
    }

    fn known(&self) -> io::Result<bool> {
        Ok(self.active.initialized()
            || match &self.source {
                Source::Store { file, .. } => file.try_exists()?,
                Source::Pretend => false,
                Source::Ready(_) => true,
                #[cfg(test)]
                Source::Closed => true,
            })
    }

    async fn get(&self) -> io::Result<&Device> {
        self.opened(false).await
    }

    /// `pressed`: the person is there, so the system may ask them for its key.
    async fn opened(&self, pressed: bool) -> io::Result<&Device> {
        self.active
            .get_or_try_init(|| async {
                let device = match &self.source {
                    Source::Store { file, of, relayed, relays } => {
                        let (file, of) = (file.clone(), *of);
                        let who =
                            tokio::task::spawn_blocking(move || identity(&file, of, pressed)).await.map_err(gone)??;
                        let ways = Endpoint::builder(presets::Minimal);
                        let ways = if *relayed { ways.clear_ip_transports() } else { ways };
                        who.bind(ways, relays.clone()).await?
                    }
                    Source::Pretend => {
                        let who = Identity::open(Arc::new(Temporary::default()))?;
                        who.bind(Endpoint::builder(presets::Minimal).clear_ip_transports(), RelayMode::Default).await?
                    }
                    Source::Ready(device) => device.clone(),
                    #[cfg(test)]
                    Source::Closed if !pressed => return Err(io::Error::other(nova_keys::OLDER)),
                    #[cfg(test)]
                    Source::Closed => {
                        Identity::open(Arc::new(Temporary::default()))?.online(RelayMode::Disabled).await?
                    }
                };
                if let Some(says) = self.says.get() {
                    device.logs_to(says.clone());
                }
                self.door.send(device.door()).await.map_err(gone)?;
                Ok(device)
            })
            .await
    }

    // A host may already have accepted the last proof when this engine was killed.
    // The saved id can ask about that grant. It cannot create one or replay the digits.
    async fn warm(&self) -> io::Result<()> {
        let device = self.get().await?;
        let mut pending = std::collections::VecDeque::from(device.pending()?);
        let mut checks = JoinSet::new();
        loop {
            while checks.len() < 4
                && let Some(id) = pending.pop_front()
            {
                let device = device.clone();
                checks.spawn(async move { (id, device.resume_pair(id).await) });
            }
            let Some(result) = checks.join_next().await else { return Ok(()) };
            match result {
                Ok((id, Ok(road))) => *self.first.lock().map_err(gone)? = Some((id, road)),
                // Only a wait for an existing grant may start over. A refusal ends it.
                Ok((id, Err(e))) if e.kind() == io::ErrorKind::TimedOut => pending.push_back(id),
                _ => {}
            }
        }
    }

    async fn pair(&self, link: &str, digits: &str) -> io::Result<EndpointId> {
        let (id, _) = parse(link, digits)?;
        let device = self.opened(true).await?;
        let road = match device.pair(link, digits).await {
            Ok(road) => road,
            Err(error) => {
                let mut why = unpaired(&error);
                let lost =
                    why == Some(Unpaired::Silent) || why.is_none() && error.kind() != io::ErrorKind::PermissionDenied;
                if lost && !online(device).await {
                    why = Some(Unpaired::Offline);
                }
                return Err(why.map_or(error, Into::into));
            }
        };
        *self.first.lock().map_err(gone)? = Some((id, road));
        Ok(id)
    }

    async fn answer(&self, ask: Ask) -> io::Result<(Answer, Option<Box<dyn Stream>>)> {
        let answer = match ask {
            Ask::Cancel => {
                self.cancel()?;
                Answer::Done
            }
            Ask::Invite | Ask::InviteThread(_) => {
                let thread = if let Ask::InviteThread(id) = ask { Some(id) } else { None };
                let serial = self.cancel()?;
                let device = self.opened(true).await?;
                let offer = {
                    let latest = self.opening.lock().map_err(gone)?;
                    if serial != *latest {
                        return Err(refused(()));
                    }
                    device.reserve_invite(thread)?
                }
                .await?;
                Answer::Invitation(offer.link, offer.digits)
            }
            Ask::List if !self.known()? => Answer::List(vec![]),
            Ask::List => Answer::List(self.get().await?.devices()?),
            Ask::Guests if !self.known()? => Answer::Guests(vec![]),
            Ask::Guests => Answer::Guests(self.get().await?.guests()?),
            Ask::Connect(_) | Ask::Remove(_) if !self.known()? => return Err(refused(())),
            Ask::Pair(link, digits) => Answer::Paired(self.pair(&link, &digits).await?),
            Ask::Find(said) => {
                let words = Words::read(&said).map_err(refused)?;
                let device = self.opened(true).await?;
                match words::finds(device, words, words::today()).await {
                    Ok(link) => Answer::line(&link),
                    Err(_) if !online(device).await => return Err(Unpaired::Offline.into()),
                    Err(error) => return Err(error),
                }
            }
            // `serve` has the line on which they are good.
            Ask::Words => return Err(refused(())),
            Ask::Remove(id) => {
                self.cancel()?;
                self.get().await?.remove(id).await?;
                self.first.lock().map_err(gone)?.take_if(|(host, _)| *host == id);
                Answer::Done
            }
            Ask::Connect(id) => {
                let first = self.first.lock().map_err(gone)?.take_if(|(host, _)| *host == id);
                let road = if let Some((_, road)) = first { road } else { self.get().await?.road(id)? };
                return Ok((Answer::Done, Some(road.dial().await?)));
            }
            Ask::Gone(_) | Ask::Calls(_) if !self.known()? => return Err(refused(())),
            Ask::Gone(id) => {
                self.get().await?.road(id)?.gone().await;
                Answer::Done
            }
            Ask::Calls(id) => {
                self.get().await?.road(id)?.calls().await;
                Answer::Done
            }
        };
        Ok((answer, None))
    }

    /// What became of the last code, in words that every version of this line knows.
    async fn became(&self) -> io::Result<Answer> {
        let device = self.get().await?;
        let (mine, _) = device.invited()?;
        let mut spent = None;
        loop {
            let (last, became) = device.invited()?;
            match became {
                _ if last != mine => return Ok(Answer::Done),
                Invited::Used(id) => return Ok(Answer::Paired(id)),
                Invited::Gone => return Ok(Answer::Done),
                Invited::Spent if spent.get_or_insert_with(Instant::now).elapsed() >= LAST => {
                    return Ok(Answer::Refused);
                }
                Invited::Spent | Invited::Open => sleep(LOOKS).await,
            }
        }
    }

    /// Words that lead to the open link, for as long as that is open and the page with them too.
    async fn shows_words(&self, mut local: Box<dyn Stream>) -> io::Result<()> {
        let listens = async {
            let device = self.get().await?;
            let (mine, link) = device.open()?.ok_or_else(|| refused(()))?;
            let words = Words::new();
            io::Result::Ok((device, mine, words, Teller::listens(device, words, words::today(), link).await?))
        };
        let (device, mine, words, teller) = match listens.await {
            Ok(it) => it,
            Err(error) => {
                let no = error.kind() == io::ErrorKind::PermissionDenied;
                let no = if no { Answer::Refused } else { Answer::Unavailable };
                return timeout(WAIT, send(&mut *local, no)).await.map_err(gone)?;
            }
        };
        let said = timeout(WAIT, send(&mut *local, Answer::line(&words.text()))).await;
        let is_open = || matches!(device.invited(), Ok((last, Invited::Open)) if last == mine);
        let open = async {
            while is_open() {
                sleep(LOOKS).await;
            }
        };
        let over = async {
            if matches!(said, Ok(Ok(()))) {
                tokio::select! { () = open => {}, _ = local.read_u8() => {} }
            }
        };
        teller.tells(over, is_open).await;
        Ok(())
    }

    async fn serve(&self, mut local: Box<dyn Stream>) -> io::Result<()> {
        let ask = timeout(WAIT, read(&mut *local)).await.map_err(gone)??;
        if matches!(ask, Ask::Words) {
            return self.shows_words(local).await;
        }
        let invites = matches!(ask, Ask::Invite);
        let waits = matches!(ask, Ask::Gone(_) | Ask::Calls(_) | Ask::Connect(_));
        let answer = tokio::select! {
            it = self.answer(ask) => it,
            // Whoever asked has heard it in another way, or left. A call that nobody waits for any more would keep the address
            // that did not answer, also for the next one.
            _ = local.read_u8(), if waits => return Ok(()),
        };
        let mut why = None;
        let (reply, remote) = match answer.inspect_err(|e| why = Unpaired::of(e)) {
            Ok(ok) => ok,
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => (Answer::Refused, None),
            Err(e) if e.to_string() == nova_keys::OLDER => (Answer::Closed, None),
            Err(_) => (Answer::Unavailable, None),
        };
        let invites = invites && matches!(reply, Answer::Invitation(..));
        timeout(WAIT, send(&mut *local, reply)).await.map_err(gone)??;
        if let Some(why) = why {
            return timeout(WAIT, send(&mut *local, why)).await.map_err(gone)?;
        }
        if invites {
            // A window closes this line at once, and then nobody waits for more.
            let became = tokio::select! {
                it = self.became() => it?,
                _ = local.read_u8() => return Ok(()),
            };
            timeout(WAIT, send(&mut *local, became)).await.map_err(gone)??;
        }
        if let Some(remote) = remote {
            forward(local, remote).await?;
        }
        Ok(())
    }

    async fn listen(self: Arc<Self>, folder: PathBuf) -> io::Result<()> {
        let dir = folder.join("road");
        if let Err(e) = fs::create_dir(&dir)
            && (e.kind() != io::ErrorKind::AlreadyExists || !fs::symlink_metadata(&dir)?.is_dir())
        {
            return Err(e);
        }
        let mut listener = Local::of(&dir)?.listen()?;
        let service = self;
        let mut jobs = JoinSet::new();
        if service.known().unwrap_or(false) {
            let startup = service.clone();
            jobs.spawn(async move { startup.warm().await });
        }
        loop {
            tokio::select! {
                Some(_)=jobs.join_next(), if !jobs.is_empty()=>{},
                next=listener.next(), if jobs.len()<64=>{
                    let stream=next?;
                    let service=service.clone();
                    jobs.spawn(async move{service.serve(stream).await});
                }
            }
        }
    }
}

/// Only a wait that ran out is silence. A line that was closed may have been a no.
/// Where there is no relay nobody can tell.
async fn online(device: &Device) -> bool {
    device.relays() == 0 || device.relay_answers().await.unwrap_or(true)
}

fn unpaired(error: &io::Error) -> Option<Unpaired> {
    Unpaired::of(error).or((error.kind() == io::ErrorKind::TimedOut).then_some(Unpaired::Silent))
}

async fn forward(mut local: Box<dyn Stream>, remote: Box<dyn Stream>) -> io::Result<()> {
    let begun = AtomicBool::new(false);
    let result = pipe(&mut *local, remote, &begun).await;
    // The notice belongs on the local pipe alone, and never behind half a frame of the host. Then the next try says it.
    if let Err(error) = &result
        && !begun.load(Ordering::Relaxed)
        && let Some(bye) = nova_link::Refusal::notice(error)
    {
        let (mut ear, line, send) = nova_link::open(local);
        line.end(Some(nova_link::Out::words(&bye)?));
        timeout(WAIT, send).await.map_err(gone)??;
        let _ = timeout(Duration::from_secs(2), async { while ear.frame().await.is_ok() {} }).await;
        return Ok(());
    }
    result
}

/// `begun`: something of the host may stand on the local pipe.
async fn pipe(local: &mut dyn Stream, remote: Box<dyn Stream>, begun: &AtomicBool) -> io::Result<()> {
    let (mut window, mut to_window) = split(local);
    let (mut host, mut to_host) = split(remote);
    let mut replies = std::pin::pin!(async {
        let mut first = [0; 1024];
        let n = host.read(&mut first).await?;
        begun.store(n > 0, Ordering::Relaxed);
        to_window.write_all(&first[..n]).await?;
        copy(&mut host, &mut to_window).await?;
        to_window.shutdown().await
    });
    tokio::select! {
        result = copy(&mut window, &mut to_host) => {
            result?;
            to_host.shutdown().await?;
            return replies.await;
        }
        result = &mut replies => result?,
    }
    // Named pipes have no half close. Give the last reply the same time to be read as at the host.
    let _ = timeout(Duration::from_secs(2), copy(&mut window, &mut sink())).await;
    Ok(())
}

impl nova_link::Outside for Service {
    fn join(&self, link: String, digits: String) -> Later<'_, io::Result<()>> {
        let digits = Zeroizing::new(digits);
        Box::pin(async move { self.pair(&link, &digits).await.map(drop) })
    }

    fn online(&self) -> Later<'_, bool> {
        // It is asked while it pairs, so it is open.
        Box::pin(async { if let Some(device) = self.active.get() { online(device).await } else { true } })
    }

    fn leaves(&self) {
        if let Some(device) = self.active.get() {
            device.leaves();
        }
    }

    fn back(&self) -> Later<'_, ()> {
        Box::pin(async {
            if let Some(device) = self.active.get() {
                device.back().await;
            }
        })
    }

    fn paired(&self) -> Later<'_, io::Result<Vec<nova_link::Computer>>> {
        Box::pin(async {
            if !self.known()? {
                return Ok(vec![]);
            }
            // listen owns startup for a known device. A search must neither block nor cancel it.
            let device = self.active.get().ok_or(io::ErrorKind::WouldBlock)?;
            let mut all = vec![];
            for peer in device.devices()?.into_iter().filter(|p| p.outgoing) {
                let road = device.road(peer.id)?;
                all.push(nova_link::Computer { id: peer.id.to_string(), road: Box::new(road) });
            }
            Ok(all)
        })
    }

    fn lets_in(&self, who: &str) -> bool {
        let all = self.active.get().map(|device| device.devices());
        // Before it is open nobody knows, and nobody comes in either.
        !matches!(all, Some(Ok(all)) if !all.iter().any(|it| it.incoming && it.id.to_string() == who))
    }

    fn look(&self) -> Later<'_, io::Result<Option<nova_link::Way>>> {
        Box::pin(async {
            if !self.known()? {
                return Ok(None);
            }
            let device = self.get().await?;
            let all = device.devices()?;
            if all.is_empty() {
                return Ok(None);
            }
            let relays = device.relays();
            let may = all.iter().filter(|it| it.incoming).map(|it| it.id.to_string()).collect();
            Ok(Some(nova_link::Way { relays, open: relays == 0 || device.relay_answers().await?, may }))
        })
    }
}

struct Managed {
    service: Arc<Service>,
    start: Option<Later<'static, io::Result<()>>>,
    running: Option<JoinHandle<io::Result<()>>>,
    next: mpsc::Receiver<Door>,
    remote: Option<Door>,
}

fn managed(folder: &Path, source: Source) -> Managed {
    let (door, next) = mpsc::channel(1);
    let service = Arc::new(Service::new(source, door));
    let start = Some(Box::pin(service.clone().listen(folder.to_owned())) as Later<'static, _>);
    Managed { service, start, running: None, next, remote: None }
}

impl Drop for Managed {
    fn drop(&mut self) {
        if let Some(job) = &self.running {
            job.abort();
        }
    }
}

impl Managed {
    async fn door(&mut self) -> io::Result<&mut Door> {
        // The host takes its lock before first asking the door for a stream.
        if let Some(start) = self.start.take() {
            let says = self.service.says.get().cloned();
            self.running = Some(tokio::spawn(async move {
                let done = start.await;
                if let (Err(why), Some(says)) = (&done, says) {
                    says(&format!("Nova's windows can't reach other computers until Nova restarts: {why}."));
                }
                done
            }));
        }
        if self.remote.is_none() {
            self.remote = Some(self.next.recv().await.ok_or_else(|| gone(()))?);
        }
        self.remote.as_mut().ok_or_else(|| gone(()))
    }
}

impl nova_link::Door for Managed {
    fn outside(&self) -> Option<Arc<dyn nova_link::Outside>> {
        Some(self.service.clone())
    }

    fn logs_to(&mut self, to: nova_link::Says) {
        let _ = self.service.says.set(to);
    }

    fn next(&mut self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async { self.door().await?.next().await })
    }

    fn admit(&mut self) -> Later<'_, io::Result<nova_link::Accepted>> {
        Box::pin(async { self.door().await?.admit().await })
    }
}

/// Pass this factory to the engine program. Local-only use never touches a key store or a relay.
pub fn host(folder: &Path, pretend: bool) -> Option<Box<dyn nova_link::Door>> {
    let source = if pretend { Source::Pretend } else { stored(folder, "nova.road.v1", false, RelayMode::Default) };
    Some(Box::new(managed(folder, source)))
}

/// For a computer that others only reach over the net, as a server: it goes out to a relay and has no port open, neither to
/// the world nor to its own network.
pub fn host_relayed(folder: &Path, relays: RelayMode) -> Box<dyn nova_link::Door> {
    Box::new(managed(folder, stored(folder, "nova.road.v1", true, relays)))
}

/// For a walk over two computers: its keys stay as those of a person do, but below a name of their own. A new folder with
/// the usual one would take over what an older Nova of the person left in the keychain. `relayed`: only by a relay.
/// It writes into `road/ways` how the open lines go, one each: whose, `true` by a relay, and the bytes that went and came.
pub fn host_by(folder: &Path, relayed: bool) -> Option<Box<dyn nova_link::Door>> {
    let mut door = managed(folder, stored(folder, "nova.road.walk", relayed, RelayMode::Default));
    let (service, file) = (door.service.clone(), folder.join("road/ways"));
    let listens = door.start.take()?;
    door.start = Some(Box::pin(async {
        tokio::select! {
            done = listens => done,
            done = writes_ways(service, file) => done,
        }
    }));
    Some(Box::new(door))
}

async fn writes_ways(service: Arc<Service>, file: PathBuf) -> io::Result<()> {
    loop {
        let mut all = String::new();
        if let Some(device) = service.active.get() {
            for id in device.devices()?.iter().map(|it| it.id) {
                if let Some(it) = device.path(id)? {
                    all += &format!("{id} {} {} {}\n", it.relay, it.sent, it.received);
                }
            }
        }
        // In one move, so that nobody reads half of it. Somebody who reads it just now keeps it for this time.
        let new = file.with_extension("new");
        let _ = fs::write(&new, all).and_then(|()| fs::rename(&new, &file));
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn stored(folder: &Path, of: &'static str, relayed: bool, relays: RelayMode) -> Source {
    Source::Store { file: folder.join("road/profile"), of, relayed, relays }
}

impl Device {
    /// Serve an already configured device, including one with a private relay set.
    pub fn managed(&self, folder: &Path) -> Box<dyn nova_link::Door> {
        Box::new(managed(folder, Source::Ready(self.clone())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncRead, ReadBuf, join};
    use tokio::sync::oneshot;

    struct Refuses;
    impl AsyncRead for Refuses {
        fn poll_read(
            self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
            _: &mut ReadBuf<'_>,
        ) -> std::task::Poll<io::Result<()>> {
            std::task::Poll::Ready(Err(crate::wire::no_entry()))
        }
    }

    #[tokio::test]
    async fn no_word_of_nova_stands_behind_half_a_word_of_the_other_computer() {
        for (begun, says) in [(&b""[..], true), (&b"half a fra"[..], false)] {
            let (local, mut window) = tokio::io::duplex(4096);
            let remote = join(begun.chain(Refuses), sink());
            let forwards = tokio::spawn(forward(Box::new(local), Box::new(remote)));
            let mut heard = vec![0; 4096];
            let mut all = vec![];
            while let Ok(Ok(n @ 1..)) = timeout(Duration::from_secs(1), window.read(&mut heard)).await {
                all.extend_from_slice(&heard[..n]);
            }
            drop(window);
            let _ = forwards.await.expect("it goes on");
            assert!(all.starts_with(begun));
            assert_eq!(all.len() > begun.len(), says, "{:?}", String::from_utf8_lossy(&all));
        }
    }

    #[test]
    fn only_who_was_waited_for_in_vain_is_silent() {
        assert_eq!(unpaired(&io::ErrorKind::TimedOut.into()), Some(Unpaired::Silent));
        assert_eq!(unpaired(&gone(())), None, "it may have answered with a no");
        assert_eq!(unpaired(&Unpaired::Digits.into()), Some(Unpaired::Digits));
        assert_eq!(unpaired(&io::Error::other("The key store is locked.")), None);
        assert_eq!(unpaired(&refused(())), None, "nobody knows why");
    }

    /// The engine runs for days, so it can be older than the window.
    #[tokio::test]
    async fn an_engine_that_cannot_say_why_is_no_other_trouble() {
        let folder = tempfile::tempdir().expect("folder");
        fs::create_dir(folder.path().join("road")).expect("road");
        let mut door = Local::of(&folder.path().join("road")).expect("local").listen().expect("door");
        let old = tokio::spawn(async move {
            let mut pairs = door.next().await.expect("the window");
            let _: Ask = read(&mut *pairs).await.expect("asks");
            send(&mut *pairs, Answer::Refused).await.expect("says no");
        });
        let id = Identity::open(Arc::new(Temporary::default())).expect("key").id();
        let link = format!("{}{id}.{:032x}", crate::dial::PREFIX, 1);
        let error = Control::of(folder.path()).expect("control").pair(&link, "123456").await.expect_err("refused");
        assert_eq!(error.to_string(), "Couldn't connect these devices.");
        old.await.expect("done");
    }

    /// It hangs up on what it does not know. Then the link stands there alone, as before.
    #[tokio::test]
    async fn an_engine_that_knows_no_words_gives_none_at_once() {
        let folder = tempfile::tempdir().expect("folder");
        fs::create_dir(folder.path().join("road")).expect("road");
        let mut door = Local::of(&folder.path().join("road")).expect("local").listen().expect("door");
        let old = tokio::spawn(async move { drop(door.next().await.expect("the window")) });
        let control = Control::of(folder.path()).expect("control");
        assert!(timeout(Duration::from_secs(5), control.words()).await.expect("at once").is_err());
        old.await.expect("done");
    }

    #[tokio::test]
    async fn looking_for_a_service_never_waits_for_device_startup() {
        use nova_link::Outside;
        let device = Identity::open(Arc::new(Temporary::default()))
            .expect("temporary keys")
            .online(RelayMode::Disabled)
            .await
            .expect("no relay");
        let (door, _receiver) = mpsc::channel(1);
        let service = Service::new(Source::Ready(device.clone()), door);
        let (release, wait) = oneshot::channel();
        let startup = service.active.get_or_init(|| async {
            wait.await.expect("opening");
            device.clone()
        });
        tokio::pin!(startup);
        tokio::select! {biased;
            _=&mut startup=>panic!("device already ready"),
            ()=std::future::ready(())=>{}
        }
        for _ in 0..2 {
            let answer =
                timeout(Duration::from_millis(100), service.paired()).await.expect("search blocked by startup");
            assert!(answer.is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock));
        }
        release.send(()).expect("ready");
        startup.await;
        assert!(service.paired().await.expect("available").is_empty());
        device.close().await;
    }

    #[tokio::test]
    async fn closing_the_sheet_while_the_device_opens_also_cancels_the_offer() {
        let (door, _) = mpsc::channel(1);
        let service = Service::new(Source::Pretend, door);
        let device = Identity::open(Arc::new(Temporary::default()))
            .expect("temporary keys")
            .online(RelayMode::Disabled)
            .await
            .expect("no relay");
        let (release, wait) = oneshot::channel();
        let startup = service.active.get_or_init(|| async {
            wait.await.expect("opening");
            device.clone()
        });
        tokio::pin!(startup);
        tokio::select! {biased;
            _=&mut startup=>panic!("device already ready"),
            ()=std::future::ready(())=>{}
        }
        let request = service.answer(Ask::Invite);
        tokio::pin!(request);
        tokio::select! {biased;
            _=&mut request=>panic!("issued before startup"),
            ()=std::future::ready(())=>{}
        }
        let closed = timeout(Duration::from_millis(100), service.answer(Ask::Cancel))
            .await
            .expect("cancel without waiting for startup");
        assert!(matches!(closed, Ok((Answer::Done, None))));
        release.send(()).expect("ready");
        startup.await;
        assert!(request.await.is_err(), "the sheet closed before the device became ready");
        assert!(matches!(service.answer(Ask::Invite).await, Ok((Answer::Invitation(..), None))));
        device.close().await;
    }

    /// The engine starts, looks and lists without a question. Only who adds a device is there to answer one.
    #[tokio::test]
    async fn a_key_that_only_the_person_can_open_waits_until_they_press() {
        let (door, _receiver) = mpsc::channel(1);
        let service = Service::new(Source::Closed, door);
        let answers = async |ask: Ask| {
            let (mut window, local) = tokio::io::duplex(LIMIT);
            send(&mut window, ask).await.expect("asked");
            // A window has its answer and leaves. Only who stays on the line hears later what became of a code.
            let hears = async move { read::<Answer>(&mut window).await.expect("an answer") };
            let (served, answer) = tokio::join!(service.serve(Box::new(local)), hears);
            served.expect("served");
            answer
        };
        assert!(service.warm().await.is_err());
        for ask in [Ask::List, Ask::Guests] {
            assert!(matches!(answers(ask).await, Answer::Closed));
        }
        assert!(matches!(answers(Ask::Invite).await, Answer::Invitation(..)));
        assert!(matches!(answers(Ask::List).await, Answer::List(peers) if peers.is_empty()));
        service.active.get().expect("open now").close().await;
    }

    /// Its key store can wait for a password, or fail, and one from before this question hangs up on it. Then the engine here
    /// knows nothing of another computer. (An older one counted as proof here until a reader saw that it says nothing.)
    #[tokio::test(start_paused = true)]
    async fn an_engine_here_that_cannot_look_calls_nobody_away() {
        use nova_link::{Door as _, Road as _};
        let answers: [(&str, fn() -> Option<Answer>, bool); 4] = [
            ("its key is closed", || Some(Answer::Closed), false),
            ("its key store fails", || Some(Answer::Unavailable), false),
            ("an older one", || None, false),
            ("it is away", || Some(Answer::Done), true),
        ];
        let id = iroh::SecretKey::generate().public();
        for (name, answer, ends) in answers {
            let dir = tempfile::tempdir().expect("a folder");
            let within = dir.path().join("road");
            fs::create_dir(&within).expect("a folder");
            let mut door = Local::of(&within).and_then(|it| it.listen()).expect("a pipe");
            let engine = tokio::spawn(async move {
                while let Ok(mut window) = door.next().await {
                    assert!(matches!(read(&mut *window).await, Ok(Ask::Gone(_))));
                    if let Some(says) = answer() {
                        send(&mut *window, says).await.expect("said");
                    }
                }
            });
            let road = Control::of(dir.path()).expect("a road").road(id);
            assert_eq!(timeout(Duration::from_secs(600), road.gone()).await.is_ok(), ends, "{name}");
            engine.abort();
        }
    }

    /// The way of a window to another computer goes over the engine here. That computer wakes and calls in the moment in which
    /// a dial to it ends: the window hears it, and does not rest first.
    #[tokio::test(start_paused = true)]
    async fn a_window_hears_who_wakes_while_its_dial_ends() {
        use nova_link::Door as _;
        let dir = tempfile::tempdir().expect("a folder");
        let within = dir.path().join("road");
        fs::create_dir(&within).expect("a folder");
        let mut door = Local::of(&within).and_then(|it| it.listen()).expect("a pipe");
        let (dials, mut dialled) = mpsc::unbounded_channel();
        let engine = tokio::spawn(async move {
            let awake = tokio::sync::broadcast::Sender::new(8);
            let mut n = 0;
            while let Ok(mut window) = door.next().await {
                let (awake, dials) = (awake.clone(), dials.clone());
                match read(&mut *window).await {
                    Ok(Ask::Connect(_)) => {
                        n += 1;
                        let last = n == 12;
                        let _ = dials.send(Instant::now());
                        tokio::spawn(async move {
                            sleep(Duration::from_secs(1)).await;
                            if last {
                                let _ = awake.send(());
                            }
                            let _ = send(&mut *window, Answer::Unavailable).await;
                        });
                    }
                    Ok(Ask::Calls(_)) => {
                        let mut calls = awake.subscribe();
                        tokio::spawn(async move {
                            tokio::select! {
                                Ok(()) = calls.recv() => drop(send(&mut *window, Answer::Done).await),
                                _ = window.read_u8() => {}
                            }
                        });
                    }
                    // Nobody knows whether it is away.
                    _ => {}
                }
            }
        });
        let road = Control::of(dir.path()).expect("a road").road(iroh::SecretKey::generate().public());
        let (_up, _down) = nova_link::connect(road, "window");
        let mut all = vec![];
        for _ in 0..14 {
            all.push(dialled.recv().await.expect("a dial"));
        }
        let (before, woke, after) = (all[11] - all[10], all[12] - all[11], all[13] - all[12]);
        assert!(before > Duration::from_millis(2900), "it rests after a dial: {before:?}");
        assert!(woke < Duration::from_millis(1500), "it was awake, and the next dial came after {woke:?}");
        assert!(after > Duration::from_millis(2900), "one call is one dial: {after:?}");
        engine.abort();
    }

    // A named pipe cannot close only its writing half. Until it sees a disconnect the window can stay idle forever.
    #[tokio::test(start_paused = true)]
    async fn a_clean_end_releases_the_pipe_even_when_the_window_stays_open() {
        let (mut window, local) = tokio::io::duplex(32);
        let (mut host, remote) = tokio::io::duplex(32);
        let task = tokio::spawn(forward(Box::new(local), Box::new(remote)));
        host.write_all(b"last words").await.expect("last words");
        host.shutdown().await.expect("engine closed");
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!task.is_finished(), "closed before an unread reply had time to arrive");
        let mut words = [0; 10];
        window.read_exact(&mut words).await.expect("last reply");
        assert_eq!(&words, b"last words");
        timeout(Duration::from_millis(1100), task)
            .await
            .expect("the window may never write again")
            .expect("pipe task")
            .expect("last reply");
        assert!(window.write_u8(1).await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_window_that_finished_writing_still_gets_a_slow_final_reply() {
        let (mut window, local) = tokio::io::duplex(8);
        let (mut host, remote) = tokio::io::duplex(8);
        let task = tokio::spawn(forward(Box::new(local), Box::new(remote)));
        window.write_all(b"stop").await.expect("stop");
        window.shutdown().await.expect("last act");
        let mut act = Vec::new();
        host.read_to_end(&mut act).await.expect("the act arrived");
        assert_eq!(act, b"stop");
        tokio::time::sleep(Duration::from_secs(5)).await;
        host.write_all(b"stopped").await.expect("late reply");
        host.shutdown().await.expect("last reply");
        let mut words = Vec::new();
        window.read_to_end(&mut words).await.expect("window");
        assert_eq!(words, b"stopped");
        task.await.expect("pipe task").expect("closing");
    }
}
