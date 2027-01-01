//! The one inbox: brings what came in from everywhere into one file (`nova-brain`), puts it in order once a day, and
//! lets windows and agents at it. Nothing that lies in there goes anywhere by itself. The one exception has a switch of
//! its own at each place, off until the person says yes there: one question a day goes to the agent they chose for Nova.

use crate::{
    Host,
    decisions::{SERVICES, calls::Calls, sender_of},
    foreign, loops, no,
    tools::{ago, data, did, put_did, refuse, step},
    words,
};
use nova_brain::{
    Brain, Came, ask, page,
    read::{self, Words},
};
use nova_mcp::mailbox::{
    BRINGS, HEARS as HEARS_MAIL, MARKS as MARKS_MAIL, NAMES_FILES, PLACE, TAKES_FILE, WHOLE_TALK, looked_for,
};
use nova_model::{
    Body, Decided, DecisionId, Does, Down, Gone, HostId, ItemId, MAIL, Ms, No, NoCode, Pick, Row, Sent, Server,
    ThingId, What, Who, WorkspaceId,
    brain::{AskBrain, Attached, DoFeed, DoTalk, GotBrain, Kind, LETTERS, Look, MEETINGS, MailWay, Rest, Talk, Which},
    health::{QUARTER, Spending, Tokens, Used},
    servers::{Login, Works},
    tools::{Did, Sorted},
};
use nova_store::{Keep, News, now};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicI64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::{sync::Notify, task::spawn_blocking, time::timeout};
use uuid::Uuid;

const AGENTS: &str = "agents";
const MESSAGES: &str = "messages";
/// The keys of mailboxes begin with this, and the server follows.
pub const MAILS: &str = "mail:";
const SLACK: &str = "slack";
/// Files that came with letters lie here, each for so long. Those of letters that one writes lie elsewhere.
pub(crate) const LETTERS_AT: &str = "attached";
const KEPT: Duration = Duration::from_secs(30 * 86_400);
/// So many packs of letters in one go. The next look goes on from there.
const PACKS: usize = 40;
/// So much of a session, so many bytes of an answer, and so many messages at once.
const ITEMS: u32 = 500;
const WORDS: usize = 4 << 10;
const MANY: usize = 5_000;
/// What another computer keeps of this one: so many talks that are open, as many that were sent, those that are put off, of
/// each so many of the last messages, and so many bytes of words. What was sent has its own bytes: it takes none from the rest.
const COPIES: u32 = 500;
const PUT_OFF: u32 = 100;
const LAST: usize = 8;
const COPIED: usize = 1 << 20;
/// So long it waits for the other windows to ask which computer the person is at, and so long the answer counts.
const HEARS: std::time::Duration = std::time::Duration::from_millis(700);
const SITS: Ms = 10_000;
/// Whoever touched nothing for so long has left it, also with Nova in front.
const LEFT: Ms = 5 * 60_000;

/// What a computer said of the person: since when nobody touched it, and whether Nova is in front there.
#[derive(Clone, Copy)]
struct Sits {
    on: HostId,
    touched: Ms,
    said: Ms,
    front: bool,
}
/// So long somebody waits for the rest of a conversation: less than a message waits for the words of a letter in its box.
const COMPLETES: std::time::Duration = std::time::Duration::from_millis(1_800);
/// So long an agent waits for what its question makes Nova fetch.
const ARRIVES: std::time::Duration = std::time::Duration::from_secs(8);
/// So often at most, while somebody looks.
const NEAR: Ms = 3_000;
const HOUR: Ms = 3_600_000;
/// So many questions about letters in one round.
const QUESTIONS: usize = 3;
/// Under this name the store keeps which model reads them.
const READER: &str = "reader";
/// In the night, or with the first look after it.
const NIGHT: u32 = 4;
const FAR: u32 = 5;
/// What a mailbox says within so long is one look.
const TOGETHER: Duration = Duration::from_millis(300);
const CLOSED: &str = "Nova may not read your messages yet. Allow it in System Settings, Privacy & Security, Full Disk Access, and start Nova again.";

/// What was deleted of the talks with agents, and which went to another project. It is said in the middle of other work,
/// which must not wait for the file. So whoever comes to the file next, to read or to write, does it there first.
#[derive(Default)]
struct Went {
    moved: Vec<(String, String)>,
    /// How many went to another project since the start, and where each is now: what was read before it went must not
    /// bring it back.
    moves: u64,
    places: HashMap<String, String>,
    /// Whether all talks were compared with the sessions since the start.
    checked: bool,
    talks: Vec<String>,
    entries: Vec<String>,
    /// All of it since the start: what was read before it was deleted must not come in after that.
    ever: HashSet<String>,
}

/// A test can stand between working out who waits and saying it.
#[cfg(feature = "pretend")]
pub static BEFORE_SAID: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

pub struct Inbox {
    brain: Mutex<Result<Brain, String>>,
    pub calls: Calls,
    pub asked: Notify,
    /// The person named a folder with meetings, or came to look.
    pub named: Notify,
    meetings: Mutex<Watch>,
    /// What the sources of the cards read, until it is taken in.
    kept: Mutex<BTreeMap<String, Vec<Came>>>,
    /// The cards that stand open, the last changed last, and how far the work file was read for them.
    standing: Mutex<(nova_model::Rev, Vec<nova_model::Decision>)>,
    /// How far it was read for letters of servers that are no mailbox, while there was none.
    no_letters: Mutex<String>,
    /// The open cards of services by the page that they are about, as the last look had them.
    cards: Mutex<Option<HashMap<String, (DecisionId, String)>>>,
    /// The open cards of letters by what the letter is called, the oldest first, as the last look had them.
    letters: Mutex<Option<Vec<(String, DecisionId)>>>,
    /// What waits for the person, as every window of theirs was told last.
    waits: Mutex<Vec<Talk>>,
    /// Held from working that out until it is said, so that no older list comes after a newer one. Taken before `brain`.
    saying: Mutex<()>,
    /// How far the Inbox had turned when they were told, and the open cards of letters then.
    told: Mutex<Option<(u64, Cards)>>,
    /// The cards that went with their talks when these were done, by the number with which it is taken back.
    closed: Mutex<HashMap<i64, Vec<DecisionId>>>,
    gone: Mutex<Went>,
    /// What agents may read there, in words. Beside the file, so that a start never waits for a look.
    open: Mutex<Vec<String>>,
    /// When what lies on this computer itself was looked at last.
    near: AtomicI64,
    /// The programs of mailboxes that say by themselves what is new, so that each is heard once.
    heard: Mutex<HashMap<nova_model::ServerId, std::sync::Weak<nova_mcp::client::Client>>>,
    /// One look at a time, and when the last one began.
    looks: tokio::sync::Mutex<Option<Instant>>,
    /// One at a time tells the mailboxes what is read.
    marks: tokio::sync::Mutex<()>,
    /// One question about letters at a time, and when one had no answer.
    judges: tokio::sync::Mutex<()>,
    silent: AtomicI64,
    /// Which computers could say that somebody waits. And which one was told to, last, and when.
    sits: Mutex<(Vec<Sits>, Option<(HostId, Ms)>)>,
}

/// So many letters a mailbox marks as read in one go.
const FEW: usize = 5;

/// Goes up when a mailbox says something more of each letter. 1: whether it is important there. 2: who else got it, and
/// where its answers go. 3: whether it went to the person alone.
const MARKS: u8 = 3;

/// How far a mailbox was read.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Read {
    era: String,
    last: u32,
    /// What was asked of each letter then. When Nova wants to know more of them they are all read once more.
    marks: u8,
}

/// The letters as a mailbox gives them.
fn letters_in(came: &Value) -> Vec<Came> {
    let now = now();
    let text = |of: &Value, name: &str| of[name].as_str().unwrap_or_default().to_owned();
    let one = |one: &Value| {
        let mine = one["mine"] == true;
        Came {
            ext: text(one, "id"),
            talk: text(one, "talk"),
            title: about(one["subject"].as_str().unwrap_or_default()).to_owned(),
            re: about(one["subject"].as_str().unwrap_or_default())
                != one["subject"].as_str().unwrap_or_default().trim(),
            handle: if mine { String::new() } else { text(one, "from") },
            name: text(one, "name"),
            mine,
            // A letter from the future is one with a wrong clock.
            at: one["at"].as_i64().unwrap_or(now).min(now),
            text: text(one, "text"),
            seen: one["seen"] == true,
            bulk: one["bulk"] == true,
            auto: one["auto"] == true,
            important: one["important"].as_bool(),
            aside: one["aside"] == true,
            others: one["others"].as_u64().and_then(|it| it.try_into().ok()),
            alone: one["alone"] == true,
            back: text(one, "back"),
            url: one["url"].as_str().map(str::to_owned),
            to: one["tos"].as_array().into_iter().flatten().filter_map(|it| Some(it.as_str()?.to_owned())).collect(),
            ..Came::default()
        }
    };
    came["mail"].as_array().into_iter().flatten().map(one).collect()
}

fn failed(e: &nova_brain::Error) -> No {
    no(NoCode::Failed, format!("Nova could not read its inbox: {e}"))
}

/// What is about the same, whoever answered or passed it on.
fn about(subject: &str) -> &str {
    let mut left = subject.trim();
    while let Some((before, rest)) = left.split_once(':')
        && ["re", "fw", "fwd", "aw", "wg", "sv", "antw"].contains(&before.trim().to_lowercase().as_str())
    {
        left = rest.trim();
    }
    left
}

/// The line in the talk of an agent that tells of this. The file gives each number once.
fn line_of(batch: i64) -> ItemId {
    ItemId(Uuid::new_v5(&Uuid::NAMESPACE_OID, format!("nova inbox {batch}").as_bytes()))
}

/// The open cards of the letters of each talk, the oldest first. The newest one is what the talk is answered with.
pub type Cards = HashMap<i64, Vec<DecisionId>>;

/// It gives letters and is no mailbox: all of these are one source.
fn is_other_post(it: &Server) -> bool {
    it.is_post() && it.reach.mailbox().is_none()
}

/// GitHub can refuse this question alone. A sign-in that ended and a missing program are said where the cards are.
const NOT_SAID: &str = "GitHub did not say what is new. Nova asks again soon.";

/// Agents may read what it brings.
fn is_open(it: &Server) -> bool {
    it.agents && it.inbox
}

/// Why a mailbox that is connected brings nothing now. Empty: it does, or the person does not want it here.
fn cut_off(it: &Server) -> &str {
    match &it.works {
        _ if it.mail != Some(true) => "",
        _ if !it.on => "It is switched off in Connections.",
        _ if it.login.is_some_and(|it| it != Login::Saved) => "You are signed out there. Sign in again in Connections.",
        Works::No(why) => why,
        _ => "",
    }
}

fn taken_back(it: &Body) -> bool {
    matches!(it, Body::Said(said) if said.sent == Sent::TakenBack)
}

impl Inbox {
    pub fn open(folder: &Path) -> Self {
        let brain = Brain::open(&folder.join("brain.db")).map_err(|e| format!("Nova could not open its inbox: {e}"));
        Self {
            open: Mutex::new(brain.as_ref().ok().and_then(|it| it.open_to_agents().ok()).unwrap_or_default()),
            brain: Mutex::new(brain),
            calls: Calls::default(),
            asked: Notify::new(),
            named: Notify::new(),
            meetings: Mutex::default(),
            near: AtomicI64::new(0),
            kept: Mutex::default(),
            standing: Mutex::default(),
            no_letters: Mutex::default(),
            cards: Mutex::default(),
            letters: Mutex::default(),
            waits: Mutex::default(),
            saying: Mutex::default(),
            told: Mutex::default(),
            closed: Mutex::default(),
            gone: Mutex::default(),
            heard: Mutex::default(),
            looks: tokio::sync::Mutex::default(),
            marks: tokio::sync::Mutex::default(),
            judges: tokio::sync::Mutex::default(),
            silent: AtomicI64::new(0),
            sits: Mutex::default(),
        }
    }

    /// All that a source read. Its next look says what is new since then, and what it reads again takes the place of what
    /// was not written yet.
    pub fn keeps(&self, source: &str, all: Vec<Came>) {
        if !all.is_empty() {
            let mut kept = crate::lock(&self.kept);
            let had = kept.entry(source.into()).or_default();
            had.retain(|it| all.iter().all(|new| new.ext != it.ext));
            had.extend(all);
        }
    }

    /// Of all that happened, what is deleted: whole sessions, and messages that were taken back. And what went to another
    /// project. True when there is something of it to do in the file.
    pub fn hears(&self, news: &News) -> bool {
        let talks = news.rows.iter().filter_map(|row| match row {
            Row::Gone(Gone::Thing(id)) => Some(id.to_string()),
            _ => None,
        });
        let entries = news.items.iter().filter(|it| taken_back(&it.body)).map(|it| it.id.to_string());
        let (talks, entries): (Vec<_>, Vec<_>) = (talks.collect(), entries.collect());
        let some = !talks.is_empty() || !entries.is_empty() || !news.moved.is_empty();
        if some {
            let mut gone = crate::lock(&self.gone);
            gone.ever.extend(talks.iter().chain(&entries).cloned());
            gone.talks.extend(talks);
            gone.entries.extend(entries);
            for (id, space) in &news.moved {
                let (id, space) = (id.to_string(), space.to_string());
                gone.places.insert(id.clone(), space.clone());
                gone.moved.push((id, space));
                gone.moves += 1;
            }
        }
        some
    }

    /// The computer that the person is at, of all whose windows ask for it now. For a while they all hear the same, so that
    /// one that asks later does not say it a second time.
    /// Who has Nova in front of them is there, whatever was touched after it: that computer says nothing, so none does.
    async fn sits_at(&self, on: HostId, idle: Ms, front: bool) -> HostId {
        {
            let all = &mut crate::lock(&self.sits).0;
            // What it said before is over.
            all.retain(|it| it.on != on);
            all.push(Sits { on, touched: now() - idle.max(0), said: now(), front: front && idle < LEFT });
        }
        tokio::time::sleep(HEARS).await;
        let mut sits = crate::lock(&self.sits);
        let at = now();
        sits.0.retain(|it| at - it.said < SITS);
        let last = sits.0.iter().max_by_key(|it| (it.front, it.touched, it.on)).copied();
        if let Some((is, _)) = sits.1.filter(|it| at - it.1 < SITS && !last.is_some_and(|it| it.front)) {
            return is;
        }
        let is = last.map_or(on, |it| it.on);
        sits.1 = Some((is, at));
        is
    }

    /// Who says what waits. That one looks into the Inbox first.
    fn says(&self) -> MutexGuard<'_, ()> {
        crate::lock_long(&self.saying)
    }

    pub fn waits(&self) -> MutexGuard<'_, Vec<Talk>> {
        crate::lock(&self.waits)
    }

    /// The cards of these talks. What stands as a card is answered there.
    fn carded(&self, letters: &Cards, talks: &mut [Talk]) {
        let cards = crate::lock(&self.cards);
        for talk in talks {
            let service = talk.url.as_deref().filter(|_| matches!(talk.kind, Kind::Service | Kind::Message));
            talk.card = service
                .and_then(|url| Some(cards.as_ref()?.get(page(url))?.0))
                .or_else(|| letters.get(&talk.id)?.last().copied());
        }
    }

    /// All that waits for the person, but for what is a question of its own: that is counted there.
    fn waiting(&self, b: &Brain, letters: &Cards) -> nova_brain::Result<Vec<Talk>> {
        let mut all = b.waiting()?;
        self.carded(letters, &mut all);
        let cards = crate::lock(&self.cards);
        let asked = |url: &str| cards.as_ref().and_then(|it| it.get(page(url))).is_some_and(|it| it.1 == "github");
        all.retain(|it| !it.url.as_deref().is_some_and(asked));
        Ok(all)
    }

    /// How many sessions went to another project since the start.
    fn moves(&self) -> u64 {
        crate::lock(&self.gone).moves
    }

    /// Who asks was in this project so many moves ago. When one went meanwhile, the answer can have what is none of theirs.
    fn same(&self, moves: u64) -> Result<(), No> {
        if self.moves() == moves {
            Ok(())
        } else {
            Err(no(NoCode::Failed, "A session changed its project. Try again."))
        }
    }

    /// Where the sessions are, as the store had it. Nova can have ended after one went, and before it was written here.
    fn places(&self, all: impl Iterator<Item = (ThingId, WorkspaceId)>) -> Result<(), No> {
        if crate::lock(&self.gone).checked {
            return Ok(());
        }
        let all: Vec<_> = all.map(|(id, space)| (id.to_string(), space.to_string())).collect();
        self.with(|b| {
            let mut gone = crate::lock(&self.gone);
            // What went since the store was read is where it went to.
            b.now_in(AGENTS, all.iter().map(|(id, space)| (&**id, &**gone.places.get(id).unwrap_or(space))))?;
            gone.checked = true;
            Ok(())
        })
    }

    pub fn open_to_agents(&self) -> Vec<String> {
        crate::lock(&self.open).clone()
    }

    pub fn with<T>(&self, does: impl FnOnce(&mut Brain) -> nova_brain::Result<T>) -> Result<T, No> {
        match &mut *crate::lock_long(&self.brain) {
            Ok(brain) => {
                let mut gone = crate::lock(&self.gone);
                if !gone.talks.is_empty() || !gone.entries.is_empty() {
                    brain.gone(AGENTS, &gone.talks, &gone.entries).map_err(|e| failed(&e))?;
                    gone.talks.clear();
                    gone.entries.clear();
                }
                if !gone.moved.is_empty() {
                    let all = gone.moved.iter().map(|it| (&*it.0, &*it.1));
                    brain.now_in(AGENTS, all).map_err(|e| failed(&e))?;
                    gone.moved.clear();
                }
                drop(gone);
                let came = does(brain).map_err(|e| failed(&e));
                if let Ok(open) = brain.open_to_agents() {
                    *crate::lock(&self.open) = open;
                }
                // Else as much of the file stays in memory as the largest thing that was ever done with it took.
                brain.rests();
                came
            }
            Err(why) => Err(no(NoCode::Failed, why.clone())),
        }
    }
}

/// What is there from before gets sorted in pieces of so many talks, and in between everybody else has a turn.
const PIECE: usize = 200;
const BREATH: Duration = Duration::from_millis(20);

/// Each piece is whole by itself, so it goes on wherever this computer was switched off.
pub async fn sorts_old(host: Arc<Host>) {
    let mut said = Instant::now();
    loop {
        let one = host.clone();
        let more = spawn_blocking(move || one.inbox.with(|b| b.sorts_old(PIECE))).await;
        // The disk is full, or whatever it is. It is not done, so it is tried again.
        let Ok(Ok(more)) = more else {
            tokio::time::sleep(Duration::from_secs(60)).await;
            continue;
        };
        // The windows ask for all of it again each time.
        if !more || said.elapsed() > Duration::from_secs(2) {
            host.says_waits(false);
            said = Instant::now();
        }
        if !more {
            return;
        }
        tokio::time::sleep(BREATH).await;
    }
}

/// Looks everywhere now and then, and when somebody asks for it.
pub async fn keep(host: Arc<Host>) {
    loop {
        host.gather().await;
        loops::point(&host, "letters");
        host.judges().await;
        let near = host.limits.mail;
        let mut comes = host.control.looks();
        let empty = host.core().windows.is_empty();
        let every = if empty { near * FAR } else { near };
        // Who opens a window does not wait for the round that was so far away while there was none.
        let comes = async { if empty { _ = comes.changed().await } else { std::future::pending().await } };
        _ = timeout(every, async {
            tokio::select! {
                () = host.inbox.asked.notified() => {}
                () = comes => {}
            }
        })
        .await;
    }
}

/// A file that is written when all is said rests for this part of the time that one waits for a speaker.
const WHOLE: u32 = 24;
/// After so many files it is kept how far that is.
const PACK: usize = 100;

/// What was read of a file of a meeting.
#[derive(Clone, Serialize, Deserialize)]
struct Had {
    /// When the file was written that was read.
    written: Ms,
    /// When the meeting was over. Whoever mends a name in it a week later changes nothing of that.
    ended: Ms,
    /// What its talk is called: how the file was called at first.
    talk: String,
    words: Words,
    /// It says when each word was said.
    timed: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Kept {
    Now(Had),
    /// As a Nova from before 0.0.12 kept it.
    Before(Ms),
}

/// How the folder with the meetings was at the last look.
#[derive(Default)]
struct Watch {
    /// All of it was read then.
    all: Option<(PathBuf, Vec<read::File>)>,
    /// Those that were written on just now: when, how large, and since when that is so.
    files: HashMap<String, (Ms, u64, Instant)>,
}

impl Watch {
    /// Nobody wrote into it for so long. The clock of another computer can have written its time, so looking counts, too.
    fn rests(&mut self, name: &str, file: &read::File, wait: Duration) -> bool {
        let is = (file.written, file.size);
        let had = self.files.get(name).copied().filter(|it| (it.0, it.1) == is);
        let since = had.map_or_else(Instant::now, |it| it.2);
        self.files.insert(name.to_owned(), (is.0, is.1, since));
        let wait_ms = wait.as_millis() as Ms;
        since.elapsed() >= wait || now() - file.written >= wait_ms
    }
}

/// A meeting that was written down is there within seconds, while somebody has Nova open. All else has its own time.
pub async fn hears(host: Arc<Host>) {
    let short = host.limits.mail / WHOLE;
    loop {
        let has = host.inbox.with(|b| b.place(MEETINGS)).is_ok_and(|it| it.is_some());
        if !has || host.core().windows.is_empty() {
            _ = timeout(host.limits.mail, host.inbox.named.notified()).await;
            continue;
        }
        let (one, began) = (host.clone(), Instant::now());
        // What went wrong stands at its place with the next look at everything.
        if let Ok(Ok(true)) = spawn_blocking(move || one.reads_meetings(false)).await {
            host.says_waits(false);
        }
        // A folder that answers slowly is asked less often.
        tokio::time::sleep(short.max(began.elapsed() * 50)).await;
    }
}

/// A stretch that is over counts no more, and neither does one of another model.
fn used_up(plans: &[Used], key: &str, model: &str, now: Ms) -> bool {
    let model = model.to_lowercase();
    let spans = plans.iter().filter(|it| it.agent == key).flat_map(|it| &it.spans);
    spans
        .filter(|it| it.model.is_empty() || model.contains(&it.model.to_lowercase()))
        .any(|it| it.percent >= 100 && it.until.is_some_and(|until| until > now))
}

impl Host {
    /// Everything once. What goes wrong in one place holds up no other, and stands at that place.
    async fn gather(self: &Arc<Self>) {
        let mut began = self.inbox.looks.lock().await;
        *began = Some(Instant::now());
        let host = self.clone();
        let done = spawn_blocking(move || {
            for (feed, does) in [
                (AGENTS, Self::from_agents as fn(&Self) -> Result<(), String>),
                ("", Self::from_github),
                (MEETINGS, Self::from_meetings),
                (MESSAGES, Self::from_messages),
            ] {
                // One that breaks holds up none of the others.
                let done = catch_unwind(AssertUnwindSafe(|| does(&host)));
                let wrong = done.unwrap_or_else(|_| Err("Nova could not read it.".into())).err().unwrap_or_default();
                if !feed.is_empty() {
                    _ = host.inbox.with(|b| b.looked(feed, now(), &wrong));
                }
            }
        });
        loops::joined(done.await);
        self.from_mail(false).await;
        _ = self.inbox.with(|b| b.wake(now()));
        self.says_waits(false);
        self.dreams().await;
    }

    /// What the rules leave open goes to the model that the person chose, many letters at once and each only once. At a limit,
    /// and for an hour after a question without an answer, everything stays as the rules say.
    async fn judges(self: &Arc<Self>) {
        let Ok(_one) = self.inbox.judges.try_lock() else { return };
        for _ in 0..QUESTIONS {
            let quiet = now() - self.inbox.silent.load(Relaxed) < HOUR;
            let Some(pick) = self.reader().filter(|it| !quiet && !self.at_its_limit(it)) else { return };
            let Some(agent) = self.agents.iter().find(|it| it.name() == pick.agent && it.reads().is_some()) else {
                return;
            };
            self.mailboxes();
            let Ok(Some((question, shown))) = self.inbox.with(|b| b.unsure(now())) else { return };
            // Each question costs something: should this break before the answer is kept, it is not asked again at once.
            self.inbox.silent.store(now(), Relaxed);
            let agent = self.in_use(agent);
            let Some(it) = self.asking(&*agent, agent.read(question, pick.model.clone())).await else { return };
            let model = it.model.or(pick.model.clone()).unwrap_or_default();
            _ = self.inbox.with(|b| b.took(now(), &pick.agent, &model, &it.spent));
            // What it says after the person chose otherwise counts no more.
            if self.reader().as_ref() != Some(&pick) {
                self.inbox.silent.store(0, Relaxed);
                return;
            }
            // An answer that nobody can read says nothing of any letter, and none of them goes there again.
            let said = crate::decisions::sort::object(&it.words).unwrap_or_default();
            _ = self.inbox.with(|b| b.judges(&said, &shown));
            self.inbox.silent.store(0, Relaxed);
        }
    }

    /// The model that the person chose to read letters.
    fn reader(self: &Arc<Self>) -> Option<Pick> {
        self.write(Keep::Soon, |w| w.kept(READER, self.nova.0)).ok()?
    }

    /// Whether the plan that this one takes from is used up, for all models or for this one.
    pub(crate) fn at_its_limit(self: &Arc<Self>, pick: &Pick) -> bool {
        let key = self.key_in_use(&pick.agent);
        used_up(&self.core().plans, &key, pick.model.as_deref().unwrap_or_default(), now())
    }

    /// What reading letters took since then, under a name of its own.
    pub(crate) fn letters_took(self: &Arc<Self>, since: Ms) -> Vec<Spending> {
        let price = self.price();
        let one = |(at, agent, model, spent): (Ms, String, String, nova_model::Spent)| {
            let tokens = Tokens::of(&spent);
            let price = crate::logs::prices::dollars(&price, &agent, &model, &spent);
            let millionths = |it: f64| (it * 1e6).round() as u64;
            let mut all = Spending {
                agent: LETTERS.into(),
                model,
                at: at - at.rem_euclid(QUARTER),
                cost: spent.dollars.map(millionths).unwrap_or_default(),
                price: price.map(millionths),
                ..Spending::default()
            };
            all.puts(tokens);
            all
        };
        self.inbox.with(|b| b.all_took(since)).unwrap_or_default().into_iter().map(one).collect()
    }

    /// Which talk has which open cards of its letters.
    pub fn letters_of(self: &Arc<Self>) -> Result<Cards, No> {
        let letters = self.letter_cards();
        self.inbox.with(|b| {
            let mut of = Cards::new();
            for (ext, id) in letters {
                if let Some(talk) = b.talk_of(&ext)? {
                    of.entry(talk).or_default().push(id);
                }
            }
            Ok(of)
        })
    }

    /// Something is another one now. Every window of the person hears what waits for them, whether it shows the Inbox or not,
    /// and also when that is the same: one on another computer that shows the list asks for it then, and not seconds later.
    pub fn waits_now(self: &Arc<Self>) {
        self.says_waits(true);
    }

    /// Without `always` nothing is said while everything in the Inbox is as it was when that was said last: a computer where
    /// nothing comes in is quiet.
    pub(crate) fn says_waits(self: &Arc<Self>, always: bool) {
        let _saying = self.inbox.says();
        let Ok(letters) = self.letters_of() else { return };
        if let Ok((all, turned)) = self.inbox.with(|b| Ok((self.inbox.waiting(b, &letters)?, b.turned()))) {
            let now = Some((turned, letters));
            let news = std::mem::replace(&mut *crate::lock(&self.inbox.told), now.clone()) != now;
            self.say_waits(all, always || news);
        }
    }

    fn say_waits(&self, all: Vec<Talk>, always: bool) {
        #[cfg(feature = "pretend")]
        if let Some(holds) = BEFORE_SAID.get() {
            holds();
        }
        let mut said = self.inbox.waits();
        if always || *said != all {
            *said = all;
            self.core().send(&Down::Waits(said.clone()), |w| w.watches && w.guest.is_none());
        }
    }

    /// Talks were done, and their cards are with them.
    fn close_cards(self: &Arc<Self>, talks: &[i64], batch: i64) {
        let closed = self.closes(talks);
        if !closed.is_empty() {
            crate::lock(&self.inbox.closed).entry(batch).or_default().extend(closed);
        }
    }

    /// The cards of these talks are done. Gives which.
    pub fn closes(self: &Arc<Self>, talks: &[i64]) -> Vec<DecisionId> {
        let Ok(letters) = self.letters_of() else { return vec![] };
        let ids: Vec<_> = talks.iter().filter_map(|it| letters.get(it)).flatten().copied().collect();
        let closed = self.write(Keep::Soon, |w| {
            let mut closed = vec![];
            for id in ids {
                let Some(card) = w.decision(id)?.filter(|it| it.state == Decided::Open && !it.busy) else { continue };
                // One that would go out to the mailbox is for the person to press.
                let done = card.choices.iter().find(|it| it.label == "Done" && it.does == Does::Back);
                if let Some(done) = done {
                    crate::decisions::decide(w, id, &done.label, card.made)?;
                    closed.push(id);
                }
            }
            Ok(closed)
        });
        closed.unwrap_or_default()
    }

    /// What was done under this number is taken back, the talks and their cards in one moment: whoever looked in between would
    /// open the talks as read. Only of this one, when it says of whom. Gives of how many talks.
    fn opens(self: &Arc<Self>, batch: i64, by: Option<&str>) -> Result<usize, No> {
        self.inbox.with(|b| {
            let many = b.undo(batch, by)?;
            if many > 0 || by.is_none() {
                self.open_cards(batch);
            }
            Ok(many)
        })
    }

    fn open_cards(self: &Arc<Self>, batch: i64) {
        for id in crate::lock(&self.inbox.closed).remove(&batch).unwrap_or_default() {
            _ = self.write(Keep::Soon, |w| crate::decisions::undo(w, id).map(drop));
        }
        crate::loops::held(self, "undo", || "cards".into());
    }

    /// What the person and their agents said to each other. Not what an agent thought or did on the way.
    fn from_agents(&self) -> Result<(), String> {
        let why = |no: No| no.words;
        self.inbox.with(|b| b.feed(AGENTS, Kind::Agent, "Agents", "")).map_err(why)?;
        let since: Ms = self.inbox.with(|b| b.cursor(AGENTS)).map_err(why)?.parse().unwrap_or(0);
        let finder = self.finds().map_err(|e| e.to_string())?;
        let (mut things, spaces) = finder.things().map_err(|e| e.to_string())?;
        // What was deleted while this file could not be opened, or before anybody said it here.
        let there: HashSet<String> = things.iter().map(|it| it.id.to_string()).collect();
        self.inbox.with(|b| b.only(AGENTS, |ext| there.contains(ext))).map_err(why)?;
        self.inbox
            .with(|b| {
                b.projects(spaces.into_iter().map(|it| (it.id.to_string(), it.name)));
                b.agents(self.agents.iter().map(|it| (it.name().into(), it.label())));
                Ok(())
            })
            .map_err(why)?;
        self.inbox.places(things.iter().map(|it| (it.id, it.workspace))).map_err(why)?;
        things.retain(|it| it.is_thread() && !it.inside && it.touched >= since);
        // The oldest first, so that whatever cuts this off, the rest is found the next time.
        things.reverse();
        for it in things {
            let mut before = u64::MAX;
            let (mut all, mut back) = (vec![], vec![]);
            loop {
                // A little at a time: others wait for the same file.
                let items = self.core().store.older(it.id, before, ITEMS).map_err(|e| e.to_string())?;
                let Some(first) = items.iter().map(|item| item.n).min() else { break };
                let past = first <= 1 || since > 0 && items.iter().any(|item| item.at < since);
                for item in items {
                    if taken_back(&item.body) {
                        back.push(item.id.to_string());
                        continue;
                    }
                    let (from, text) = match item.body {
                        Body::Said(said) if said.by == Who::Me => (None, said.text),
                        Body::Said(said) => match said.by {
                            Who::Person(by) => (Some(Cow::Owned(by.name)), said.text),
                            _ => continue,
                        },
                        Body::Words { text, done: true } => (Some(Cow::Borrowed(it.name.as_str())), text),
                        _ => continue,
                    };
                    let text = if text.len() > WORDS { nova_brain::cut(&text, WORDS).to_owned() } else { text };
                    all.push((item.at, item.n, item.id, from, text));
                }
                before = first;
                if past {
                    break;
                }
            }
            // Equal times keep the store's newest-place-first order, even across pages.
            all.sort_unstable_by_key(|row| (row.0, std::cmp::Reverse(row.1)));
            let cursor = it.touched.to_string();
            let talk = it.id.to_string();
            let space = it.workspace.to_string();
            let handle = format!("session {talk}");
            self.inbox
                .with(|b| {
                    let gone = crate::lock(&self.inbox.gone);
                    if gone.ever.contains(&talk) {
                        all.clear();
                    } else if !gone.ever.is_empty() {
                        all.retain(|row| !gone.ever.contains(&row.2.to_string()));
                    }
                    let space = gone.places.get(&talk).cloned().unwrap_or(space);
                    drop(gone);
                    b.gone(AGENTS, &[], &back)?;
                    let messages = all.into_iter().map(|(at, _, id, from, text)| Came {
                        ext: id.to_string(),
                        talk: talk.clone(),
                        title: it.name.clone(),
                        handle: if from.is_none() { String::new() } else { handle.clone() },
                        mine: from.is_none(),
                        name: from.map(Cow::into_owned).unwrap_or_default(),
                        at,
                        text,
                        seen: true,
                        thing: Some(talk.clone()),
                        space: Some(space.clone()),
                        ..Came::default()
                    });
                    b.put_messages(AGENTS, messages, Some(&cursor), now())
                })
                .map_err(why)?;
        }
        Ok(())
    }

    /// The cards that stand open, the last changed last. None is ever deleted, so after years there are thousands of others:
    /// after the first look only what changed since the last one is read.
    fn standing(&self, core: &crate::Core) -> nova_store::Result<Vec<nova_model::Decision>> {
        let mut had = crate::lock(&self.inbox.standing);
        if had.0 == 0 {
            *had = (core.store.rev(), core.store.open_cards()?);
            return Ok(had.1.clone());
        }
        for row in core.store.rows(had.0)? {
            let Row::Decision(it) = row else { continue };
            had.1.retain(|was| was.id != it.id);
            if it.state == Decided::Open {
                had.1.push(it);
            }
        }
        had.0 = core.store.rev();
        Ok(had.1.clone())
    }

    /// What the sources of the cards read at their last look, all of it and not only what became a card. Nobody else looks
    /// into the Inbox between taking it and having it there: the card is there already. What cannot be written says so at
    /// its source, holds up no other and comes with the next look.
    fn from_cards(&self) {
        crate::lock_long(&self.inbox.kept).retain(|source, all| {
            let name = nova_model::begins_large(source).replace("Github", "GitHub");
            let done = self.inbox.with(|b| {
                // People write there, and a talk is a talk.
                let kind = if source == SLACK { Kind::Message } else { Kind::Service };
                b.feed(source, kind, &name, "")?;
                b.put(source, all, None, now())?;
                b.looked(source, now(), "")
            });
            let Err(no) = done else { return false };
            _ = self.inbox.with(|b| b.looked(source, now(), &no.words));
            true
        });
    }

    /// The same, and what became of the cards. And mail of
    /// servers that are no mailbox, which there is only as cards. Letters of a mailbox have a source of their own, and those
    /// of one that was taken away have none: once they came back as a source called "Mail" that nobody could remove.
    fn from_services(&self) -> Result<(), String> {
        let why = |no: No| no.words;
        let lost = |e: nova_store::Error| e.to_string();
        self.from_cards();
        // One that was answered as a card is done here, too. In one moment: what another look opened again since the cards were
        // read would be closed for good.
        let done = self.inbox.with(|b| {
            let cards = match self.standing(&self.core()) {
                Ok(it) => it,
                Err(e) => return Ok(Err(e)),
            };
            let open: HashMap<String, (DecisionId, String)> = cards
                .iter()
                .filter(|it| it.source == "github" || SERVICES.iter().any(|s| s.name() == it.source))
                .filter_map(|it| Some((page(it.url.as_deref()?).to_owned(), (it.id, it.source.clone()))))
                .collect();
            // The first look after a start knows of no change.
            let had = crate::lock(&self.inbox.cards).replace(open.clone());
            crate::loops::held(self, "services", || format!("{} open", open.len()));
            let was = had.as_ref().unwrap_or(&open);
            for (url, (_, source)) in was.iter().filter(|it| !open.contains_key(it.0)) {
                b.decided(source, url)?;
            }
            for (url, (id, source)) in open.iter().filter(|it| !was.contains_key(it.0)) {
                let back = self.core().store.write(Keep::Soon, |w| crate::decisions::was_taken_back(w, *id));
                match back {
                    Ok((true, _)) => _ = b.taken_back(source, url)?,
                    Ok(_) => {}
                    Err(e) => return Ok(Err(e)),
                }
            }
            Ok(Ok(()))
        });
        done.map_err(why)?.map_err(lost)?;
        let posts = self.core().store.write(Keep::Soon, |w| w.servers()).map_err(lost)?.0;
        let others: BTreeSet<_> = posts.iter().filter(|it| is_other_post(it)).map(|it| it.id).collect();
        if others.is_empty() {
            return Ok(());
        }
        let mailbox = posts.iter().any(|it| it.reach.mailbox().is_some() && it.mail == Some(true));
        let had = self.inbox.with(|b| b.cursor(MAIL)).map_err(why)?;
        // All of it at one moment. A letter that came in between would be new here and done at once.
        let mut core = self.core();
        // With other servers all of them are read once more, and after a start, as a newer Nova may rate them otherwise.
        let of = format!("{:?} {others:?} {mailbox} ", core.store.start());
        let none = crate::lock(&self.inbox.no_letters).clone();
        let since = [&had, &none].into_iter().find_map(|it| it.strip_prefix(&of)?.parse().ok()).unwrap_or(0);
        let card = |row| if let Row::Decision(it) = row { Some(it) } else { None };
        let changed = core.store.rows(since).map_err(lost)?.into_iter().filter_map(card);
        // What stands open is rated anew with each look: the person may have written to whoever sent it.
        let stood = self.standing(&core).map_err(lost)?.into_iter().filter(|it| it.rev <= since);
        let mails: Vec<_> = stood.chain(changed).filter(|it| it.source == MAIL).collect();
        let from =
            |w: &mut nova_store::Write| mails.iter().map(|it| sender_of(w, it.id)).collect::<Result<Vec<_>, _>>();
        let from = core.store.write(Keep::Soon, from).map_err(lost)?.0;
        let cursor = format!("{of}{}", core.store.rev());
        drop(core);
        crate::loops::held(self, "inbox", || "cards".into());
        let mut mails: Vec<_> = mails.iter().zip(from).collect();
        mails.retain(|(_, from)| from.as_ref().map_or(!mailbox, |it| others.contains(&it.0)));
        // No letter is known to be from these servers. What is here from others stays as it is.
        if mails.is_empty() && !had.starts_with(&of) {
            *crate::lock(&self.inbox.no_letters) = cursor;
            return Ok(());
        }
        let came: Vec<_> = mails
            .iter()
            .map(|(it, from)| Came {
                ext: it.id.to_string(),
                talk: it.id.to_string(),
                title: it.title.clone(),
                // By the address it is the same person as in every other source.
                handle: [from.as_ref().map_or("", |it| &it.1), &it.from, MAIL]
                    .into_iter()
                    .find(|it| !it.is_empty())
                    .unwrap_or_default()
                    .into(),
                name: it.from.clone(),
                at: it.made,
                text: if it.whole.is_empty() { it.why.clone() } else { it.whole.clone() },
                url: it.url.clone(),
                ..Came::default()
            })
            .collect();
        self.inbox
            .with(|b| {
                // Another look was first, or the source was taken away. The next look brings what is missing.
                if b.cursor(MAIL)? != had {
                    return Ok(Ok(()));
                }
                // A letter waits as long as its card stands open, also when its server does not count now. That is asked in this
                // moment: what was taken back since the cards were read would be done again here, and stay so.
                let open = match self.standing(&self.core()) {
                    Ok(all) => all.iter().map(|it| it.id.to_string()).collect::<Vec<_>>(),
                    Err(e) => return Ok(Err(e)),
                };
                b.feed(MAIL, Kind::Mail, "Mail", "")?;
                b.put(MAIL, &came, Some(&cursor), now())?;
                b.over(MAIL, &open)?;
                b.looked(MAIL, now(), "").map(Ok)
            })
            .map_err(why)?
            .map_err(lost)
    }

    fn from_meetings(&self) -> Result<(), String> {
        self.reads_meetings(true).map(drop)
    }

    /// What was written down since the last look. One that somebody still speaks in is not there yet. `always`: also when
    /// the folder is as it was. True: something is another one now.
    fn reads_meetings(&self, always: bool) -> Result<bool, String> {
        let why = |no: No| no.words;
        // One look at a time: two would take in the same one with two names.
        let mut watch = crate::lock(&self.inbox.meetings);
        let Some(folder) = self.inbox.with(|b| b.place(MEETINGS)).map_err(why)? else { return Ok(false) };
        let folder = PathBuf::from(folder);
        let mut files =
            read::meetings(&folder).map_err(|_| format!("The folder {} cannot be read.", folder.display()))?;
        if !always && watch.all.as_ref().is_some_and(|it| it.0 == folder && it.1 == files) {
            return Ok(false);
        }
        watch.all = None;
        let listed = files.clone();
        // Of two that say the same the one with the times counts.
        files.sort_by_key(|it| !read::is_timed(&it.path));
        let had = self.inbox.with(|b| b.cursor(MEETINGS)).map_err(why)?;
        let first = had.is_empty();
        let mut had: HashMap<String, Kept> = serde_json::from_str(&had).unwrap_or_default();
        let called =
            |it: &read::File| it.path.strip_prefix(&folder).unwrap_or(&it.path).to_string_lossy().replace('\\', "/");
        let there: HashSet<String> = files.iter().map(called).collect();
        watch.files.retain(|name, _| there.contains(name));
        let keeps = |had: &HashMap<String, Kept>| {
            let cursor = serde_json::to_string(had).unwrap_or_default();
            self.inbox.with(|b| b.put(MEETINGS, &[], Some(&cursor), now())).map_err(why)
        };
        let (mut unread, mut waits, mut news, mut done) = (None, false, false, 0);
        for file in files {
            let name = called(&file);
            let mut before = match had.get(&name) {
                Some(Kept::Now(it)) if it.written == file.written => {
                    watch.files.remove(&name);
                    continue;
                }
                Some(Kept::Now(it)) => Some(it.clone()),
                _ => None,
            };
            // An older Nova had it, and knew nothing of it but its words.
            let old = matches!(had.get(&name), Some(Kept::Before(at)) if *at == file.written);
            // What was read of it before stays, and the next look tries again.
            let Ok(bytes) = fs::read(&file.path) else {
                unread.get_or_insert(name);
                continue;
            };
            // One that is not words is passed over, until it is written anew.
            let (text, broke) = read::whole(&file.path, &bytes);
            let mut all = read::meeting(&folder, &file.path, file.written, &text);
            let met = read::met(&file.path, &text, &all, broke);
            let words = Words::of(&all);
            let slack = self.limits.mail;
            let goes_on = read::may_go_on(&file, met.long, words, slack.as_millis() as Ms);
            // Whoever adds a folder or asks for a look has what is in it.
            let at_once = first || old || always && had.contains_key(&name);
            if !watch.rests(&name, &file, if goes_on { slack } else { slack / WHOLE }) && !at_once {
                waits = true;
                continue;
            }
            watch.files.remove(&name);
            let timed = met.long.is_some();
            let mut now_had = Had { written: file.written, ended: file.written, talk: name.clone(), words, timed };
            // Some programs write each meeting over the one before. That one stays as it is.
            if let Some(it) = &before
                && words.are_enough()
                && it.words.are_enough()
                && !self.inbox.with(|b| b.shares(MEETINGS, &it.talk, &all)).map_err(why)?
            {
                now_had.talk = format!("{name}@{}", file.written);
                before = None;
            }
            // The same one under another name, or in another kind of file.
            let twin = if before.is_none() && words.many > 0 {
                self.inbox.with(|b| b.met_as(MEETINGS, &words.name())).map_err(why)?
            } else {
                None
            };
            let stem = |name: &str| Path::new(name).with_extension("");
            let twin = twin.filter(|it| words.are_enough() || stem(&it.0) == stem(&name));
            let mut writes = true;
            if let Some((talk, ended, had_times)) = &twin {
                let is = |it: &Kept| matches!(it, Kept::Now(it) if it.talk == *talk);
                had.retain(|other, it| there.contains(other) || !is(it));
                if had.iter().any(|(other, it)| *other != name && is(it)) {
                    writes = timed && !had_times;
                }
                (now_had.talk, now_had.ended) = (talk.clone(), *ended);
            } else if let Some(it) = &before {
                now_had.talk.clone_from(&it.talk);
                // Another file says the same with the times beside it.
                let better = |(other, one): (&String, &Kept)| {
                    *other != name
                        && matches!(one, Kept::Now(one) if one.talk == it.talk && one.timed && one.words == words)
                };
                writes = now_had.timed || !had.iter().any(better);
            }
            let more = before.as_ref().is_some_and(|it| it.words.go_on(&all));
            if let Some(it) = before.as_ref().filter(|_| !more) {
                now_had.ended = it.ended;
            }
            let long_ago = first && file.written < now() - 24 * HOUR;
            let seen = if before.is_some() { !more } else { long_ago || old || twin.is_some() };
            for it in &mut all {
                it.seen = seen;
                it.at += now_had.ended - file.written;
                // The first name of its file is what it is called here.
                if now_had.talk != name {
                    it.ext = it.ext.replacen(&name, &now_had.talk, 1);
                    it.talk.clone_from(&now_had.talk);
                }
            }
            let talk = now_had.talk.clone();
            had.insert(name, Kept::Now(now_had));
            if writes {
                self.inbox.with(|b| b.meeting(MEETINGS, &talk, &all, &met, &words.name(), now())).map_err(why)?;
                news = true;
            }
            done += 1;
            // Should Nova end in between, the rest is read once more and is there once.
            if done % PACK == 0 {
                keeps(&had)?;
            }
        }
        // Also of an empty folder: what comes from now on is news.
        if first || done > 0 {
            keeps(&had)?;
        }
        if let Some(name) = unread {
            return Err(format!("{name} cannot be read."));
        }
        watch.all = (!waits).then_some((folder, listed));
        Ok(news)
    }

    fn from_messages(&self) -> Result<(), String> {
        let why = |no: No| no.words;
        let Some(file) = self.inbox.with(|b| b.place(MESSAGES)).map_err(why)? else { return Ok(()) };
        let mut last: i64 = self.inbox.with(|b| b.cursor(MESSAGES)).map_err(why)?.parse().unwrap_or(0);
        loop {
            let read = read::messages(Path::new(&file), last, now() - 365 * 24 * HOUR, MANY);
            let (all, to) = read.map_err(|e| match e.sqlite_error_code() {
                Some(
                    nova_brain::Code::CannotOpen
                    | nova_brain::Code::PermissionDenied
                    | nova_brain::Code::AuthorizationForStatementDenied,
                ) => CLOSED.to_owned(),
                _ => format!("Your messages could not be read: {e}"),
            })?;
            if to == last {
                return Ok(());
            }
            last = to;
            self.inbox.with(|b| b.put(MESSAGES, &all, Some(&to.to_string()), now())).map_err(why)?;
        }
    }

    /// What concerns the person at GitHub, asked for beside the cards.
    fn from_github(&self) -> Result<(), String> {
        // Whoever took it out of the Inbox, also while it is asked, has nothing left of it, and needs all of it.
        let has = || self.inbox.with(|b| b.place("github")).map(|it| it.is_some()).map_err(|no| no.words);
        let had = has()?;
        let Some(github) = self.source("github") else { return self.from_services() };
        let all = github.brings(!had);
        _ = self.inbox.with(|b| b.looked("github", now(), if all.is_some() { "" } else { NOT_SAID }));
        if let Some(all) = all.filter(|_| !had || has() == Ok(true)) {
            self.inbox.keeps("github", all);
        }
        self.from_services()
    }

    /// The file where it may take a while. Everything else goes on meanwhile.
    pub async fn files<T: Send + 'static>(
        self: &Arc<Self>,
        does: impl FnOnce(&mut Brain) -> nova_brain::Result<T> + Send + 'static,
    ) -> Result<T, No> {
        let host = self.clone();
        let done = spawn_blocking(move || host.inbox.with(does)).await;
        done.unwrap_or_else(|_| Err(no(NoCode::Failed, "Nova could not read its inbox.")))
    }

    /// `for_agent`: only where agents may read.
    async fn from_mail(self: &Arc<Self>, for_agent: bool) {
        let Ok(boxes) = self.inbox.calls.servers(self, |it| it.reach.mailbox().is_some()) else { return };
        // Switched off for the Inbox it stays, and only brings nothing. Taken away it goes, with its letters.
        // Who cannot say which are there says nothing about which are gone.
        let Ok(there) = self.write(Keep::Soon, |w| w.servers()) else { return };
        let kept: HashSet<_> = there.iter().map(|it| format!("{MAILS}{}", it.id)).collect();
        _ = self
            .files(move |b| {
                let gone = |key: &String| key.starts_with(MAILS) && !kept.contains(key);
                b.keys()?.iter().filter(|key| gone(key)).try_for_each(|key| b.drop_feed(key))
            })
            .await;
        for it in &there {
            if let Some(address) = it.reach.mailbox() {
                let feed = format!("{MAILS}{}", it.id);
                _ = self.inbox.with(|b| {
                    let site = b.place(&feed)?.unwrap_or_default();
                    b.feed(&feed, Kind::Mail, address, &site)
                });
            }
        }
        // With a mailbox go the files of its letters.
        let (all, ids) = (self.folder.join(LETTERS_AT), there.iter().map(|it| it.id.0.simple().to_string()));
        let ids: HashSet<_> = ids.collect();
        _ = spawn_blocking(move || {
            let all = fs::read_dir(all).into_iter().flatten().flatten();
            all.filter(|it| !ids.contains(&*it.file_name().to_string_lossy()))
                .for_each(|it| _ = fs::remove_dir_all(it.path()));
        })
        .await;
        self.mailboxes();
        let reads: Vec<_> = boxes.iter().filter(|it| it.works == Works::Yes).collect();
        // One that is only cut off for now keeps its place and its letters. Why it is, is said to whoever looks, and never
        // kept: it can be over long before the next round.
        for it in there.iter().filter(|it| it.reach.mailbox().is_some() && reads.iter().all(|one| one.id != it.id)) {
            _ = self.inbox.with(|b| b.looked(&format!("{MAILS}{}", it.id), now(), ""));
        }
        if !for_agent {
            self.marks_mail().await;
        }
        for it in reads.into_iter().filter(|it| !for_agent || is_open(it)) {
            let looks = async {
                // First, so that nothing comes between the look and this. The letters come whatever becomes of it, but a
                // password that was refused is not said once more. An agent that waits for a code does not wait for it.
                if !for_agent
                    && let Err(why) = self.hears_mail(it).await
                    && (why.is_empty() || nova_mcp::mailbox::is_not_taken(&why))
                {
                    return Err(why);
                }
                self.letters(it, for_agent).await
            };
            let wrong = looks.await.err().unwrap_or_default();
            _ = self.inbox.with(|b| b.looked(&format!("{MAILS}{}", it.id), now(), &wrong));
        }
        self.found_letters();
    }

    /// While somebody could see it a mailbox says by itself that something came, or was read or put away elsewhere. Then
    /// Nova looks at that moment, here and for the cards.
    async fn hears_mail(self: &Arc<Self>, it: &Server) -> Result<(), String> {
        let one = self.at_mailbox_that_works(it).await?;
        let client = self.inbox.calls.client(self, it).await?;
        let on = !self.core().windows.is_empty();
        let said = self.inbox.calls.call(it, &client, HEARS_MAIL, &json!({"on": on})).await;
        said.map_err(nova_mcp::client::Fault::words)?;
        drop(one);
        let mut news = client.news();
        let first = {
            let mut heard = crate::lock(&self.inbox.heard);
            heard.retain(|_, it| it.strong_count() > 0);
            let new = Arc::downgrade(&client);
            let was = heard.insert(it.id, new.clone());
            !was.is_some_and(|was| was.ptr_eq(&new))
        };
        if !first {
            return Ok(());
        }
        // Only the news: held any longer the program would never end.
        drop(client);
        let host = self.clone();
        self.spawn(async move {
            while news.changed().await.is_ok() {
                // Often several come at once.
                tokio::time::sleep(TOGETHER).await;
                news.mark_unchanged();
                host.control.was_tried(MAIL);
                host.inbox.asked.notify_one();
            }
        });
        Ok(())
    }

    /// What the person cleared here is read in their mailbox, and unread again when they took that back. Nothing else is
    /// ever changed there. One that cannot be reached hears it with a later look.
    async fn marks_mail(self: &Arc<Self>) {
        let _one = self.inbox.marks.lock().await;
        let Ok(boxes) = self.inbox.calls.servers(self, |it| it.reach.mailbox().is_some()) else { return };
        for it in boxes.iter().filter(|it| it.works == Works::Yes) {
            let feed = format!("{MAILS}{}", it.id);
            // A mailbox does one thing after the other. What the person asks it for goes in between, and waits for a few at
            // most.
            loop {
                let Ok((read, unread)) = self.inbox.with(|b| b.unmarked(&feed, now())) else { return };
                let seen = unread.is_empty();
                let mut ids = if seen { read } else { unread };
                ids.truncate(FEW);
                if ids.is_empty() {
                    break;
                }
                let Ok(client) = self.inbox.calls.client(self, it).await else { break };
                let given = json!({"ids": ids, "seen": seen});
                let Ok(came) = self.inbox.calls.call(it, &client, MARKS_MAIL, &given).await else { break };
                let came = crate::decisions::calls::body(&came);
                let changed: Vec<String> = serde_json::from_value(came["changed"].clone()).unwrap_or_default();
                if self.inbox.with(|b| b.marked(&feed, &ids, &changed, seen, now())).is_err() {
                    break;
                }
            }
        }
    }

    /// Whether a mailbox is there, and whether agents and Nova's model may read it, is said in one place, and counts here
    /// from that moment. What came from one that is there no more, also what an older Nova left behind, nobody sees.
    fn mailboxes(self: &Arc<Self>) {
        let all = self.write(Keep::Soon, |w| w.servers());
        _ = self.inbox.with(|b| {
            if let Ok(all) = &all {
                for key in b.keys()? {
                    let there = match key.strip_prefix(MAILS) {
                        Some(id) => all.iter().any(|it| it.id.to_string() == id),
                        None if key == MAIL => all.iter().any(is_other_post),
                        None => continue,
                    };
                    b.is_away(&key, !there)?;
                }
            }
            for feed in b.feeds(now())?.iter().filter(|it| it.key.starts_with(MAILS)) {
                let of = |it: &&Server| feed.key.strip_prefix(MAILS) == Some(&*it.id.to_string());
                let it = all.as_ref().ok().and_then(|all| all.iter().find(of));
                let may = it.is_some_and(is_open);
                let asks = may && it.is_some_and(|it| it.thinks);
                if may != feed.agents {
                    b.lets_agents(&feed.key, may)?;
                }
                if asks != feed.asks {
                    b.lets_ask(&feed.key, asks)?;
                }
            }
            // The one switch of Slack is for its tools and for what of it lies here.
            if let (Ok(all), Some(feed)) = (&all, b.feeds(now())?.iter().find(|it| it.key == SLACK)) {
                let mut all = all.iter().filter(|it| it.reach.is_slack()).peekable();
                let may = all.peek().is_some() && all.all(|it| it.agents && it.inbox);
                if may != feed.agents {
                    b.lets_agents(SLACK, may)?;
                }
            }
            Ok(())
        });
    }

    /// A letter stands as a card and in its talk. What the person did with the card is done there, too.
    /// All of it in one moment, or what was taken back in between is done once more, and then opened as read.
    fn letter_cards(self: &Arc<Self>) -> Vec<(String, DecisionId)> {
        let says = self.inbox.with(|b| {
            let had = crate::lock(&self.inbox.letters).clone();
            // The first look after a start knows of no change.
            let first = had.is_none();
            let was = had.unwrap_or_default();
            let done = |state: &Decided| matches!(state, Decided::Chosen { .. } | Decided::Handled { .. });
            let Ok(mut open) = self.standing(&self.core()) else { return Ok(was) };
            let read = self.write(Keep::Soon, |w| {
                open.retain(|it| it.source == MAIL);
                open.sort_by_key(|it| (it.made, it.id));
                // Another service for mail has its letters in the Inbox under the number of their card.
                let ext =
                    |it: &nova_model::Decision| if it.same.is_empty() { it.id.to_string() } else { it.same.clone() };
                let open: Vec<_> = open.iter().map(|it| (ext(it), it.id)).collect();
                let mut over = vec![];
                for (ext, id) in was.iter().filter(|it| !open.contains(it)) {
                    if w.decision(*id)?.is_some_and(|it| done(&it.state)) {
                        over.push(ext.clone());
                    }
                }
                let mut back = vec![];
                for (ext, id) in open.iter().filter(|it| !first && !was.contains(it)) {
                    if crate::decisions::was_taken_back(w, *id)? {
                        back.push(ext.clone());
                    }
                }
                Ok((open, over, back))
            });
            let Ok((open, over, back)) = read else { return Ok(was) };
            crate::loops::held(self, "letters", || format!("{} open", open.len()));
            let says = over.iter().try_for_each(|it| b.letter_done(it));
            if says.and_then(|()| back.iter().try_for_each(|it| b.letter_back(it))).is_ok() {
                *crate::lock(&self.inbox.letters) = Some(open.clone());
            }
            Ok(open)
        });
        says.unwrap_or_default()
    }

    async fn letters(self: &Arc<Self>, it: &Server, for_agent: bool) -> Result<(), String> {
        let why = |no: No| no.words;
        let feed = format!("{MAILS}{}", it.id);
        let client = self.inbox.calls.client(self, it).await?;
        let had = self.inbox.with(|b| b.cursor(&feed)).map_err(why)?;
        // First what the person wrote, so that nothing they have answered seems to wait. An agent wants what came now, and
        // of a mailbox that was only just connected that would come last, after three months.
        let mut reads: [Read; 2] = serde_json::from_str(&had).unwrap_or_default();
        let parts = [(1, false, true), (0, true, false), (1, false, false)];
        let mut left = true;
        for (n, sent, newest) in parts.into_iter().skip(usize::from(!for_agent)) {
            // The newest were all that is new there, so the mailbox is not asked for them twice.
            if n == 1 && !left {
                break;
            }
            if reads[n].marks < MARKS {
                reads[n].last = 0;
            }
            for _ in 0..PACKS {
                let given = json!({"sent": sent, "era": reads[n].era, "after": reads[n].last, "newest": newest});
                let came =
                    self.inbox.calls.call(it, &client, BRINGS, &given).await.map_err(nova_mcp::client::Fault::words)?;
                let came = crate::decisions::calls::body(&came);
                if came["gmail"] == true {
                    self.inbox.with(|b| b.is_on(&feed, "Gmail")).map_err(why)?;
                }
                let (all, more) = (letters_in(&came), came["more"] == true);
                // What lies before the newest is still to be read.
                if !(newest && more) {
                    reads[n] = Read {
                        era: came["era"].as_str().unwrap_or_default().to_owned(),
                        last: came["last"].as_u64().and_then(|it| it.try_into().ok()).unwrap_or(0),
                        marks: MARKS,
                    };
                }
                let cursor = serde_json::to_string(&reads).map_err(|e| e.to_string())?;
                let to = feed.clone();
                self.files(move |b| b.put(&to, &all, Some(&cursor), now())).await.map_err(why)?;
                if newest {
                    left = more;
                }
                if newest || !more {
                    break;
                }
            }
        }
        Ok(())
    }

    /// Asks the mailbox of this talk about it, with the names of its letters. Nothing: it is of none that answers now.
    async fn asks_mailbox(self: &Arc<Self>, feed: &str, what: &str, ids: &[String]) -> Option<Value> {
        let all = self.inbox.calls.servers(self, |it| it.reach.mailbox().is_some()).ok()?;
        let it =
            all.iter().find(|it| it.works == Works::Yes && feed.strip_prefix(MAILS) == Some(&*it.id.to_string()))?;
        let client = self.inbox.calls.client(self, it).await.ok()?;
        let came = self.inbox.calls.call(it, &client, what, &json!({"ids": ids})).await.ok()?;
        Some(crate::decisions::calls::body(&came))
    }

    /// What the mailbox has of this conversation and Nova has not: older letters, those that were put away, and what the
    /// person wrote. It is asked when somebody opens it, never ahead.
    async fn completes(self: Arc<Self>, id: i64) {
        let Ok(Some((feed, _, was, ids))) = self.files(move |b| b.named(id)).await else { return };
        let Some(came) = self.asks_mailbox(&feed, WHOLE_TALK, &ids).await else { return };
        let (all, url) = (letters_in(&came), came["url"].as_str().map(str::to_owned));
        if !all.is_empty() || url.as_ref().is_some_and(|url| was.as_ref() != Some(url)) {
            _ = self
                .files(move |b| {
                    b.joins(id, &all, now())?;
                    url.map_or(Ok(()), |url| b.is_at(id, &url))
                })
                .await;
            self.waits_now();
        }
    }

    /// Where it is on the web. What has no address yet gets it from its mailbox, and one that cannot be reached is asked
    /// by its own search.
    async fn place_of(self: &Arc<Self>, id: i64) -> Result<Option<String>, No> {
        let Some((feed, _, url, ids)) = self.files(move |b| b.named(id)).await? else { return Ok(None) };
        if url.is_some() || !feed.starts_with(MAILS) {
            return Ok(url);
        }
        if let Some(came) = self.asks_mailbox(&feed, PLACE, &ids).await {
            let url = came["url"].as_str().map(str::to_owned);
            if let Some(it) = url.clone().filter(|it| it.contains("#all/")) {
                self.files(move |b| b.is_at(id, &it)).await?;
            }
            return Ok(url);
        }
        let of = self.files(move |b| Ok(b.feeds(now())?.into_iter().find(|it| it.key == feed))).await?;
        Ok(of.filter(|it| !it.site.is_empty()).and_then(|it| looked_for(&it.name, &ids)))
    }

    /// What the mailbox that brought this letter says of it.
    async fn asks_of_letter(self: &Arc<Self>, letter: i64, what: &str, mut given: Value) -> Result<Value, No> {
        let failed = |why: String| no(NoCode::Failed, why);
        let gone = || no(NoCode::Missing, "This letter is not here any more.");
        let (feed, ext) = self.files(move |b| b.letter(letter)).await?.ok_or_else(gone)?;
        let all =
            self.inbox.calls.servers(self, |it| it.reach.mailbox().is_some()).map_err(|e| failed(e.to_string()))?;
        let it = all.into_iter().find(|it| feed.strip_prefix(MAILS) == Some(&*it.id.to_string()));
        let it = it.filter(|it| it.works == Works::Yes);
        let it = it.ok_or_else(|| failed("This mailbox cannot be reached now.".into()))?;
        given["ids"] = json!([ext]);
        let client = self.inbox.calls.client(self, &it).await.map_err(failed)?;
        let came = self.inbox.calls.call(&it, &client, what, &given).await;
        came.map(|it| crate::decisions::calls::body(&it)).map_err(|it| failed(it.words()))
    }

    async fn files_with(self: &Arc<Self>, letter: i64) -> Result<GotBrain, No> {
        let came = self.asks_of_letter(letter, NAMES_FILES, json!({})).await?;
        Ok(GotBrain::Files { letter, files: serde_json::from_value(came).unwrap_or_default() })
    }

    /// A card can stand before the first round brought its letter here. Then that is fetched now.
    async fn files_of_card(self: &Arc<Self>, card: DecisionId) -> Result<GotBrain, No> {
        let missing = || no(NoCode::Missing, "This letter is not here any more.");
        let mut fetched = false;
        // Its own letter and not the last one of its talk: each can ask something.
        let letter = loop {
            let host = self.clone();
            let found = spawn_blocking(move || {
                let Some((ext, _)) = host.letter_cards().into_iter().find(|it| it.1 == card) else {
                    return Ok((None, false));
                };
                let of = |b: &mut Brain| b.talk_of(&ext)?.map_or(Ok(None), |talk| b.in_talk(talk, &ext));
                host.inbox.with(of).map(|it| (it, true))
            });
            let found: Result<_, No> = found.await.unwrap_or_else(|_| Err(missing()));
            match found? {
                (Some(letter), _) => break letter,
                (None, true) if !fetched => {
                    let _one = self.inbox.looks.lock().await;
                    self.from_mail(false).await;
                    fetched = true;
                }
                _ => return Err(missing()),
            }
        };
        self.files_with(letter).await
    }

    /// It lies beside the other files of Nova for some weeks, and is brought again when somebody wants it after that.
    async fn gives_attached(self: &Arc<Self>, letter: i64, file: Attached) -> Result<GotBrain, No> {
        let gone = || no(NoCode::Missing, "This letter is not here any more.");
        let (feed, ext) = self.files(move |b| b.letter(letter)).await?.ok_or_else(gone)?;
        let mailbox = feed.strip_prefix(MAILS).and_then(|it| Uuid::parse_str(it).ok()).ok_or_else(gone)?;
        // The number of a letter is given again when it went, so its file lies under its mailbox and what it is called there.
        let all = self.folder.join(LETTERS_AT).join(mailbox.simple().to_string());
        let part: String = file.part.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
        let place = all.join(format!("{}-{part}", Uuid::new_v5(&mailbox, ext.as_bytes()).simple()));
        let to = place.join(crate::given::plain(&file.name));
        if !to.is_file() {
            let failed = |e: std::io::Error| no(NoCode::Failed, format!("The file could not be kept: {e}"));
            for old in fs::read_dir(&all).into_iter().flatten().flatten() {
                let age = old.metadata().and_then(|it| it.modified()).ok().and_then(|it| it.elapsed().ok());
                if age.is_some_and(|it| it > KEPT) {
                    _ = fs::remove_dir_all(old.path());
                }
            }
            fs::create_dir_all(&place).map_err(failed)?;
            // What was cut off in the middle never looks like the whole of it, and two who ask do not write into one.
            let half = place.join(format!("{}.half", Uuid::now_v7()));
            let came = self.asks_of_letter(letter, TAKES_FILE, json!({"part": part, "to": half})).await;
            let came = came.and_then(|_| from_outside(&half).and_then(|()| fs::rename(&half, &to)).map_err(failed));
            if let Err(why) = came {
                _ = fs::remove_file(&half);
                return Err(why);
            }
        }
        Ok(GotBrain::Attached(to.to_string_lossy().into_owned()))
    }

    /// Once a day, in the night or with the first look after it.
    async fn dreams(self: &Arc<Self>) {
        let Ok(last) = self.inbox.with(|b| b.last_dream()) else { return };
        let begins = {
            use chrono::{Local, TimeZone, Timelike};
            let here = Local.timestamp_millis_opt(now()).single();
            // How long ago it was four in the night here.
            here.map_or(0, |it| now() - Ms::from((it.hour() + 24 - NIGHT) % 24) * HOUR - Ms::from(it.minute()) * 60_000)
        };
        if last.is_none_or(|last| last < begins) {
            self.dream(last.unwrap_or(0)).await;
        }
    }

    async fn dream(self: &Arc<Self>, since: Ms) {
        let names = || -> nova_store::Result<Vec<String>> {
            Ok(self.finds()?.things()?.1.into_iter().filter(|it| !it.closed).map(|it| it.name).collect())
        };
        let at = now();
        let names = names().unwrap_or_default();
        if self.files(move |b| b.dream(&names, at)).await.is_err() {
            return;
        }
        self.mailboxes();
        let since = since.max(at - 7 * 24 * HOUR);
        let Ok(Some((question, ids))) = self.inbox.with(|b| b.question(since)) else { return };
        if let Some(said) = self.asks_own(question).await {
            _ = self.inbox.with(|b| b.learns(&said, &ids, now()));
        }
    }

    /// What a window asks. Only of the owner.
    pub async fn asked_of_inbox(self: &Arc<Self>, it: AskBrain) -> Result<GotBrain, No> {
        if let AskBrain::Now = it {
            if let Some(github) = self.source("github") {
                github.asks_anew();
            }
            // What was not reached may be there again. The others do not wait for one that is not.
            let ((), back) = tokio::join!(self.gather(), self.reaches_again());
            if back {
                self.gather().await;
            }
            let host = self.clone();
            tokio::spawn(async move { host.judges().await });
            let last = self.inbox.with(|b| b.last_dream())?;
            self.dream(last.unwrap_or(0)).await;
            return Ok(GotBrain::Well);
        }
        if let AskBrain::Tells { on, idle, front } = it {
            return Ok(GotBrain::Tells(self.inbox.sits_at(on, idle, front).await));
        }
        if let AskBrain::Reads(reader) = it {
            if let Some(pick) = &reader
                && !self.agents.iter().any(|it| it.name() == pick.agent && it.reads().is_some())
            {
                return Err(no(NoCode::Invalid, "This agent cannot read a letter without its tools."));
            }
            let keeps = self.write(Keep::Disk, |w| w.keep(READER, self.nova.0, reader.as_ref()));
            keeps.map_err(|e| no(NoCode::Failed, e.to_string()))?;
            self.inbox.silent.store(0, Relaxed);
            let host = self.clone();
            tokio::spawn(async move { host.judges().await });
            return Ok(GotBrain::Well);
        }
        if let AskBrain::Letter(it) = it {
            return self.does_letter(it).await;
        }
        if let AskBrain::Place(id) = it {
            return self.place_of(id).await.map(GotBrain::Place);
        }
        match it {
            AskBrain::Files(letter) => return self.files_with(letter).await,
            AskBrain::CardFiles(card) => return self.files_of_card(card).await,
            AskBrain::Attached { letter, file } => return self.gives_attached(letter, file).await,
            _ => {}
        }
        if let AskBrain::Whole(id) = it {
            // What takes longer comes with the next look, and what is here already is there now.
            _ = timeout(COMPLETES, tokio::spawn(self.clone().completes(id))).await;
        }
        let host = self.clone();
        let marks = matches!(it, AskBrain::Do { .. } | AskBrain::Back(_) | AskBrain::Undo(_));
        let done = spawn_blocking(move || match it {
            AskBrain::Look(look) => {
                let bare = look.bare;
                // What has a card is found, however short ago somebody looked.
                host.from_cards();
                // Whoever looks sees what an agent said just now.
                if now() - host.inbox.near.load(Relaxed) > NEAR {
                    host.inbox.near.store(now(), Relaxed);
                    _ = host.from_agents().and_then(|()| host.from_services());
                }
                host.mailboxes();
                let saying = host.inbox.says();
                let letters = host.letters_of()?;
                let (it, waits) = host.inbox.with(|b| {
                    b.wake(now())?;
                    let mut it = b.stream(&look, now())?;
                    host.inbox.carded(&letters, &mut it.talks);
                    let waits = host.inbox.waiting(b, &letters)?;
                    it.waits = waits.len() as u32;
                    it.letters = letters.values().flatten().copied().collect();
                    it.letters.sort_unstable();
                    Ok((it, waits))
                })?;
                host.say_waits(waits, false);
                drop(saying);
                let mut it = it;
                if !bare {
                    (it.wrote, it.writes) = (host.wrote()?, true);
                }
                it.reader = host.reader();
                it.readers = host.agents.iter().filter_map(|it| Some((it.name().into(), it.reads()?.into()))).collect();
                for one in host.write(Keep::Soon, |w| w.servers()).unwrap_or_default() {
                    let key = format!("{MAILS}{}", one.id);
                    if let Some(feed) = it.feeds.iter_mut().find(|it| it.key == key && !cut_off(&one).is_empty()) {
                        cut_off(&one).clone_into(&mut feed.wrong);
                    }
                }
                Ok(GotBrain::Stream(it))
            }
            AskBrain::Talk(id) | AskBrain::Whole(id) => {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                host.inbox.with(|b| b.talk(id).map(|(entries, facts)| GotBrain::Talk { id, entries, facts }))
            }
            AskBrain::Copy { had } => host.inbox_copy(had),
            AskBrain::Do { mut talks, does, mut how } => {
                let rest = how.rest.take();
                let asked = rest.is_some();
                let rest = rest.map(|it| host.rest_of(&it, &talks)).transpose()?.unwrap_or_default();
                if !rest.is_empty() {
                    if !how.at.is_empty() {
                        how.at.extend(rest.iter().map(|it| it.at));
                    }
                    talks.extend(rest.iter().map(|it| it.id));
                }
                // An agent of another computer did it. The line that tells of it, with its way back, is there.
                let by = if how.sorted.is_some() { "beside" } else { "you" };
                let (batch, talks) = host.inbox.with(|b| b.does_once(&talks, &does, &how, by, now()))?;
                if does == DoTalk::Done {
                    host.close_cards(&talks, batch);
                }
                host.waits_now();
                if !asked {
                    return Ok(GotBrain::Did(batch));
                }
                let went: HashSet<_> = talks.into_iter().collect();
                let mut many: HashMap<String, u32> = HashMap::new();
                for it in rest.into_iter().filter(|it| went.contains(&it.id)) {
                    *many.entry(it.feed).or_default() += 1;
                }
                Ok(GotBrain::DidAll { batch, rest: many.into_iter().collect() })
            }
            AskBrain::Moved { since, back } => {
                host.inbox.with(|b| b.moved(since, back)).map(|(sorted, back)| GotBrain::Moved { sorted, back })
            }
            AskBrain::Back(key) => {
                if let Some(batch) = host.inbox.with(|b| b.keyed(&key.to_string(), now()))? {
                    host.opens(batch, None)?;
                    host.waits_now();
                }
                Ok(GotBrain::Well)
            }
            AskBrain::Undo(batch) => {
                let many = host.opens(batch, None)?;
                host.waits_now();
                match host.takes_back(batch, many > 0) {
                    // Its line was still open to it, and there was nothing left to take back.
                    Ok(true) if many == 0 => Err(no(NoCode::Missing, "This can no longer be taken back.")),
                    _ => Ok(GotBrain::Well),
                }
            }
            AskBrain::Feed { key, does } => {
                let well = host.feed(&key, does)?;
                host.waits_now();
                Ok(well)
            }
            AskBrain::Facts => host.inbox.with(|b| b.learned().map(GotBrain::Facts)),
            AskBrain::Told(fact) => host.inbox.with(|b| b.told(fact).map(|()| GotBrain::Well)),
            AskBrain::Worth { talk, worth, always } => {
                host.inbox.with(|b| b.is_worth(talk, worth, always))?;
                host.waits_now();
                Ok(GotBrain::Well)
            }
            AskBrain::Unlearn(person) => host.inbox.with(|b| b.unlearns(person).map(|()| GotBrain::Well)),
            AskBrain::Given(talk) => host.inbox.with(|b| b.given(talk, now()).map(|()| GotBrain::Well)),
            AskBrain::Forget(fact) => host.inbox.with(|b| b.forget(fact).map(|_| GotBrain::Well)),
            AskBrain::Pull(id) => {
                let card = host.write(Keep::Soon, |w| w.decision(id)).ok().flatten();
                let pull = card.and_then(|it| host.source(&it.source)?.pull(&it.url?));
                pull.map(|it| GotBrain::Pull(Box::new(it)))
                    .ok_or_else(|| no(NoCode::Failed, "GitHub did not show it just now."))
            }
            AskBrain::Names(words) => host.inbox.with(|b| b.names(&words).map(GotBrain::Names)),
            AskBrain::Letter(_) | AskBrain::Now | AskBrain::Reads(_) | AskBrain::Tells { .. } | AskBrain::Place(_) => {
                Ok(GotBrain::Well)
            }
            AskBrain::Files(_) | AskBrain::CardFiles(_) | AskBrain::Attached { .. } => Ok(GotBrain::Well),
        });
        let done = done.await.unwrap_or_else(|_| Err(no(NoCode::Failed, "Nova could not look into its inbox.")));
        if marks && done.is_ok() {
            // Nobody waits for the mailbox: here it is done already.
            let host = self.clone();
            tokio::spawn(async move { host.marks_mail().await });
        }
        done
    }

    /// What this look finds beside that which whoever asks has before them, and needs nobody.
    fn rest_of(self: &Arc<Self>, it: &Rest, these: &[i64]) -> Result<Vec<Talk>, No> {
        let letters = self.letters_of()?;
        let but: HashSet<_> = it.but.iter().chain(these).copied().collect();
        let mut all = self.inbox.with(|b| {
            let mut all = b.all_of(&it.look, now())?;
            self.inbox.carded(&letters, &mut all);
            Ok(all)
        })?;
        all.retain(|one| !one.stays() && !but.contains(&one.id) && one.at <= it.upto[usize::from(one.bulk)]);
        // A card that asks something, or has an answer that is ready, is a question of its own.
        let plain = self.write(Keep::Soon, |w| {
            let mut plain = HashSet::new();
            for id in all.iter().filter_map(|it| it.card) {
                if w.decision(id)?.is_none_or(|it| it.state != Decided::Open || it.is_plain()) {
                    plain.insert(id);
                }
            }
            Ok(plain)
        });
        let plain = plain.map_err(|e| no(NoCode::Failed, format!("Nova could not read its cards: {e}")))?;
        all.retain(|it| it.card.is_none_or(|id| plain.contains(&id)));
        Ok(all)
    }

    /// What another computer of the person shows of this one while it is away.
    fn inbox_copy(self: &Arc<Self>, had: u64) -> Result<GotBrain, No> {
        let letters = self.letters_of()?;
        let look = |which, count| Look { which, count, ..Look::default() };
        let (mut stream, said) = self.inbox.with(|b| {
            let mut it = b.stream(&look(Which::Open, COPIES), now())?;
            it.talks.extend(b.stream(&look(Which::Later, PUT_OFF), now())?.talks);
            let mut said = b.said(&it.talks.iter().map(|it| it.id).collect::<Vec<_>>(), LAST, COPIED)?;
            let had: HashSet<_> = it.talks.iter().map(|it| it.id).collect();
            let sent = Look { way: Some(MailWay::Sent), ..look(Which::Open, COPIES) };
            let sent: Vec<_> = b.stream(&sent, now())?.talks.into_iter().filter(|it| !had.contains(&it.id)).collect();
            said.extend(b.said(&sent.iter().map(|it| it.id).collect::<Vec<_>>(), LAST, COPIED)?);
            it.talks.extend(sent);
            Ok((it, said))
        })?;
        self.inbox.carded(&letters, &mut stream.talks);
        stream.letters = letters.into_values().flatten().collect();
        stream.letters.sort_unstable();
        // The clock alone makes nothing new.
        stream.now = 0;
        stream.feeds.iter_mut().for_each(|it| it.looked = 0);
        let mut turn = DefaultHasher::new();
        serde_json::to_string(&(&stream, &said)).unwrap_or_default().hash(&mut turn);
        let turn = turn.finish().max(1);
        let copy = || GotBrain::Copy { turn, stream: Box::new(stream), said };
        Ok(if turn == had { GotBrain::Well } else { copy() })
    }

    fn feed(self: &Arc<Self>, key: &str, does: DoFeed) -> Result<GotBrain, No> {
        match does {
            DoFeed::Meetings(folder) => {
                let folder = folder.trim();
                let folder = match (folder.strip_prefix("~/"), &self.home) {
                    (Some(rest), Some(home)) => home.join(rest),
                    _ => PathBuf::from(folder),
                };
                if !folder.is_absolute() || !folder.is_dir() {
                    return Err(no(NoCode::Invalid, "This folder is not there."));
                }
                self.inbox.with(|b| b.feed(MEETINGS, Kind::Meeting, "Meetings", &folder.to_string_lossy()))?;
                self.inbox.named.notify_one();
            }
            DoFeed::Messages => {
                // A pretend one lies beside everything else of the test.
                let pretend = cfg!(feature = "pretend").then(|| self.folder.join("chat.db"));
                let file = pretend.or_else(|| Some(self.home.as_ref()?.join("Library/Messages/chat.db")));
                let Some(file) = file.filter(|_| cfg!(target_os = "macos") || cfg!(feature = "pretend")) else {
                    return Err(no(NoCode::Invalid, "Messages are only on a Mac."));
                };
                self.inbox.with(|b| b.feed(MESSAGES, Kind::Message, "Messages", &file.to_string_lossy()))?;
            }
            DoFeed::Agents(_) | DoFeed::Asks(_) | DoFeed::On(_) if key.starts_with(MAILS) => {
                return Err(no(NoCode::Invalid, "This is said at the mailbox, in Connections."));
            }
            DoFeed::Agents(_) if key == SLACK => {
                return Err(no(NoCode::Invalid, "This is said at Slack, in Connections."));
            }
            DoFeed::Agents(may) => self.inbox.with(|b| b.lets_agents(key, may))?,
            DoFeed::Asks(may) => self.inbox.with(|b| b.lets_ask(key, may))?,
            DoFeed::On(false) => self.inbox.with(|b| b.drop_feed(key))?,
            DoFeed::On(true) => {}
        }
        self.inbox.asked.notify_one();
        Ok(GotBrain::Well)
    }

    /// Where agents may not look, in words for one that found nothing.
    fn not_open(&self) -> nova_store::Result<String> {
        let there = self.inbox.with(|b| b.feeds(now())).map_err(nova_store::Error::No)?;
        let not: Vec<_> = there.iter().filter(|it| !it.agents).map(|it| words::line(&it.name)).collect();
        if not.is_empty() {
            return Ok(String::new());
        }
        Ok(format!("\nNot open to agents, the person has a switch for each in the Inbox: {}", not.join(", ")))
    }

    /// A question can come before the first look after a start.
    fn in_place(&self) -> nova_store::Result<()> {
        if crate::lock(&self.inbox.gone).checked {
            return Ok(());
        }
        let (things, _) = self.finds()?.things()?;
        self.inbox.places(things.iter().map(|it| (it.id, it.workspace))).map_err(nova_store::Error::No)
    }

    /// The project of who asks. Others in a room see nothing of what the person got.
    fn asks_inbox(self: &Arc<Self>, thing: ThingId) -> nova_store::Result<(crate::tools::Me, Option<String>, u64)> {
        let (me, moves) = self.write(Keep::Soon, |w| Ok((self.me(w, thing)?, self.inbox.moves())))?;
        if me.room {
            return refuse(NoCode::Forbidden, "Others are in this room, so its agent does not see the person's inbox.");
        }
        if me.program.is_some() {
            return refuse(
                NoCode::Forbidden,
                "Another program started this session, so it does not see the person's inbox.",
            );
        }
        self.in_place()?;
        self.mailboxes();
        // It finds what the person sees as a card.
        self.from_cards();
        let space = self.space_of(&me);
        Ok((me, space, moves))
    }

    /// A site sends its code the moment one signs in, and by itself Nova looks every two minutes. So a question of an agent
    /// fetches first what came to where agents may read, and to nowhere else. What takes longer is there for the next question.
    pub async fn fetches(self: &Arc<Self>, thing: ThingId) {
        let (host, asked) = (self.clone(), Instant::now());
        // Who may not ask makes nobody look.
        if loops::joined(spawn_blocking(move || host.may_look(thing)).await).flatten().is_none() {
            return;
        }
        let host = self.clone();
        let looks = async move {
            let mut began = host.inbox.looks.lock().await;
            if let Some(last) = *began {
                // One that began since has brought it.
                if last >= asked {
                    return;
                }
                // Who asks again and again does not make the mailbox work each time.
                tokio::time::sleep_until((last + Duration::from_millis(NEAR as u64)).into()).await;
            }
            *began = Some(Instant::now());
            // What the person opened or closed while it waited counts for this look.
            let near = host.clone();
            let open = spawn_blocking(move || {
                let open = near.may_look(thing);
                if open == Some(true) {
                    near.looks_at_messages();
                }
                open.is_some()
            });
            if loops::joined(open.await) == Some(true) {
                host.from_mail(true).await;
                host.says_waits(false);
            }
        };
        _ = timeout(ARRIVES, tokio::spawn(looks)).await;
    }

    /// Whether this one may ask, and something that brings letters is open to agents. True: also the messages of this computer.
    fn may_look(self: &Arc<Self>, thing: ThingId) -> Option<bool> {
        self.asks_inbox(thing).ok()?;
        let messages = self.inbox.with(|b| b.feeds(now())).ok()?.iter().any(|it| it.key == MESSAGES && it.agents);
        let mail = self.inbox.calls.servers(self, |it| it.reach.mailbox().is_some()).ok()?.iter().any(is_open);
        (messages || mail).then_some(messages)
    }

    fn looks_at_messages(&self) {
        let wrong = self.from_messages().err().unwrap_or_default();
        _ = self.inbox.with(|b| b.looked(MESSAGES, now(), &wrong));
    }

    /// What came in, a line for each.
    pub fn came_in(
        self: &Arc<Self>,
        thing: ThingId,
        words: &str,
        by: [&str; 2],
        days: Option<u32>,
    ) -> nova_store::Result<String> {
        let (me, space, moves) = self.asks_inbox(thing)?;
        let since = days.map_or(0, |days| now() - Ms::from(days) * 24 * HOUR);
        // Others go on meanwhile: it has a connection of its own.
        let brain = self.inbox.with(|b| b.beside()).map_err(nova_store::Error::No)?;
        let table = match brain.came(words, by, since, space.as_deref()) {
            Ok(table) => table,
            Err(e) => return refuse(NoCode::Invalid, ask::words(&e)),
        };
        self.inbox.same(moves).map_err(nova_store::Error::No)?;
        let name = [words, by[0], by[1]].into_iter().find(|it| !it.trim().is_empty()).unwrap_or("your inbox");
        self.write(Keep::Soon, |w| {
            if table.rows > 0 {
                // Anybody can have written what is in there.
                foreign::comes(w, thing, "your inbox")?;
            }
            did(w, &me, What::Found, None, name)
        })?;
        let not = self.not_open()?;
        if table.rows == 0 {
            let there = self.inbox.open_to_agents().iter().map(|it| words::line(it)).collect::<Vec<_>>().join(", ");
            return Ok(match (&*there, &*not) {
                ("", "") => {
                    "Nothing is connected that brings mail, messages or tickets, so nothing can come in.".into()
                }
                ("", _) => format!("Nothing came in that you may read.{not}"),
                _ => format!(
                    "Nothing came in that fits. Fewer words, or none, find more. What comes in here: {there}.{not}"
                ),
            });
        }
        Ok(format!(
            "{}\n`inbox` with an id gives all of it, `open` with mail:id leads the person there.{not}",
            data("the person's inbox", &table.text)
        ))
    }

    /// What this one is about, when who asks may read it.
    pub fn letter(self: &Arc<Self>, thing: ThingId, id: i64) -> nova_store::Result<String> {
        let (_, space, moves) = self.asks_inbox(thing)?;
        let title = self.inbox.with(|b| b.title(id, space.as_deref())).map_err(nova_store::Error::No)?;
        self.inbox.same(moves).map_err(nova_store::Error::No)?;
        let Some(title) = title else {
            let not = self.not_open()?;
            return refuse(
                NoCode::Missing,
                format!("There is no such letter that you may read. `inbox` gives each its number.{not}"),
            );
        };
        // Its words stand in the talk now, and anybody can have written them.
        self.write(Keep::Soon, |w| foreign::comes(w, thing, "your inbox"))?;
        Ok(words::line(&title))
    }

    /// All that was said in one of them, the last of it when that is too long.
    pub fn came_whole(self: &Arc<Self>, thing: ThingId, id: i64) -> nova_store::Result<String> {
        const MOST: usize = 16 << 10;
        let (me, space, moves) = self.asks_inbox(thing)?;
        let said = self.inbox.with(|b| {
            if b.may(&[id], space.as_deref())?.is_empty() { Ok(None) } else { b.talk(id).map(|it| Some(it.0)) }
        });
        self.inbox.same(moves).map_err(nova_store::Error::No)?;
        let Some(said) = said.map_err(nova_store::Error::No)? else {
            return refuse(
                NoCode::Missing,
                format!("There is no {id} in the inbox that you may read.{}", self.not_open()?),
            );
        };
        let mut all = vec![];
        let mut left = MOST;
        for it in said.iter().rev() {
            let text = nova_brain::cut(&it.text, left);
            let who = if it.mine { "the person" } else { &it.who };
            all.push(format!("{}, {}:\n{text}", words::line(who), ago(it.at)));
            left -= text.len();
            if left == 0 || text.len() < it.text.len() {
                all.push("What was before is too long to stand here.".into());
                break;
            }
        }
        all.reverse();
        self.write(Keep::Soon, |w| {
            foreign::comes(w, thing, "your inbox")?;
            did(w, &me, What::Read, None, "your inbox")
        })?;
        Ok(data("the person's inbox", &all.join("\n\n")))
    }

    /// A question of an agent in SQL, or in words, or in neither: what there is to ask.
    pub fn query(self: &Arc<Self>, thing: ThingId, sql: &str, words: &str) -> nova_store::Result<String> {
        let (me, space, moves) = self.asks_inbox(thing)?;
        if sql.trim().eq_ignore_ascii_case("help") || sql.trim().is_empty() && words.trim().is_empty() {
            let there = self.inbox.with(|b| b.feeds(now())).map_err(nova_store::Error::No)?;
            let may: Vec<_> = there.iter().filter(|it| it.agents).map(|it| words::line(&it.name)).collect();
            return Ok(format!("{}\nThere now: {}{}", ask::GUIDE, may.join(", "), self.not_open()?));
        }
        // Others go on meanwhile: it has a connection of its own.
        let brain = self.inbox.with(|b| b.beside()).map_err(nova_store::Error::No)?;
        match brain.ask(sql, words, space.as_deref()) {
            Ok(table) => {
                self.inbox.same(moves).map_err(nova_store::Error::No)?;
                self.write(Keep::Soon, |w| {
                    // Anybody can have written what is in there.
                    foreign::comes(w, thing, "your inbox")?;
                    did(w, &me, What::Found, None, if words.is_empty() { "your inbox" } else { words })
                })?;
                Ok(data("the person's inbox", &table.text))
            }
            Err(e) => refuse(NoCode::Invalid, ask::words(&e)),
        }
    }

    /// What came in with these words, for the search over everything: the newest few, and nothing where agents may not
    /// read. What was said to agents is found there already.
    pub fn came_with(self: &Arc<Self>, words: &str) -> Vec<String> {
        self.mailboxes();
        self.from_cards();
        let Ok(brain) = self.inbox.with(|b| b.beside()) else { return vec![] };
        let found = brain.incoming(words);
        // The first line has the names of the columns.
        found.map(|it| it.text.lines().skip(1).map(str::to_owned).collect()).unwrap_or_default()
    }

    /// The project whose talks with agents this one reads. Nothing: all of them.
    fn space_of(&self, me: &crate::tools::Me) -> Option<String> {
        (!me.nova).then(|| me.thing.workspace.to_string())
    }

    /// The line of the agent says so, wherever it was taken back. True when it did not say that before.
    fn takes_back(self: &Arc<Self>, batch: i64, well: bool) -> nova_store::Result<bool> {
        self.write(Keep::Soon, |w| {
            let Some(mut item) = w.item(line_of(batch))? else { return Ok(false) };
            let Body::Did(Did { sorted, .. }) = &mut item.body else { return Ok(false) };
            if sorted.is_none_or(|it| it.back) {
                return Ok(false);
            }
            *sorted = well.then_some(Sorted { batch, back: true });
            w.put_item(item)?;
            Ok(true)
        })
    }

    /// What an agent does with talks of the inbox. The person can take all of it back.
    pub fn sorts(self: &Arc<Self>, thing: ThingId, it: Change) -> nova_store::Result<String> {
        let (me, moves) = self.write(Keep::Soon, |w| Ok((self.me(w, thing)?, self.inbox.moves())))?;
        let sorry = nova_store::Error::No;
        let by = format!("session {thing}");
        if let Some(batch) = it.undo {
            // What the person or another agent did is not for this one to take back.
            let many = self.opens(batch, Some(&by)).map_err(sorry)?;
            if many == 0 {
                return refuse(NoCode::Missing, "You did nothing with that number.");
            }
            self.waits_now();
            self.takes_back(batch, true)?;
            return Ok(format!("Taken back for {many}. What was done with them since then stays."));
        }
        self.in_place()?;
        self.mailboxes();
        let space = self.space_of(&me);
        let mut talks = it.talks;
        if !it.sql.trim().is_empty() {
            let found = self
                .inbox
                .with(|b| Ok(b.ask(&it.sql, "", space.as_deref()).map_err(|e| ask::words(&e))))
                .map_err(sorry)?;
            match found {
                Ok(table) => talks.extend(table.ids),
                Err(why) => return refuse(NoCode::Invalid, why),
            }
        }
        let talks = self.inbox.with(|b| b.may(&talks, space.as_deref())).map_err(sorry)?;
        self.inbox.same(moves).map_err(sorry)?;
        if talks.is_empty() {
            return refuse(
                NoCode::Missing,
                "None of these is there. Give ids of talks, or SQL whose first column is one.",
            );
        }
        let to = it.to.trim().to_owned();
        let does = match &*it.does {
            "done" => DoTalk::Done,
            "seen" => DoTalk::Seen,
            "new" => DoTalk::New,
            "later" => match to.parse::<f64>().ok().filter(|hours| (0.1..=8_760.0).contains(hours)) {
                Some(hours) => DoTalk::Later(now() + (hours * HOUR as f64) as Ms),
                None => return refuse(NoCode::Invalid, "Say with `to` in how many hours it comes back."),
            },
            "topic" => DoTalk::Topic(words::line(&to)),
            "fact" if talks.len() == 1 && !to.is_empty() => {
                let new = self.inbox.with(|b| b.fact(talks[0], &words::line(&to), &by, now())).map_err(sorry)?;
                self.write(Keep::Soon, |w| did(w, &me, What::Remembered, None, &to))?;
                return Ok(if new { "Kept beside that talk." } else { "It stood there already." }.into());
            }
            "fact" => return refuse(NoCode::Invalid, "A fact is one sentence in `to`, about one talk."),
            _ => return refuse(NoCode::Invalid, "`do` is done, seen, new, later, topic, fact or undo."),
        };
        let does_it = |b: &mut Brain| b.does(&talks, &does, &by, now()).and_then(|it| Ok((it, b.by(it)?.is_some())));
        let (batch, some) = self.inbox.with(does_it).map_err(sorry)?;
        if !some {
            return Ok("They were read already.".into());
        }
        if does == DoTalk::Done {
            self.close_cards(&talks, batch);
        }
        self.waits_now();
        let many = talks.len();
        self.write(Keep::Soon, |w| {
            // The same once more, because its answer was lost, has its line.
            if w.item(line_of(batch))?.is_some() {
                return Ok(());
            }
            let sorted = Some(Sorted { batch, back: false });
            let name = format!("{many} in your inbox {}", does.to());
            put_did(w, &me, line_of(batch), Did { sorted, ..step(What::Changed, None, name) })
        })?;
        Ok(format!("Done with {many}. To take it back: do undo, to {batch}."))
    }
}

/// What the tool was told.
pub struct Change {
    pub does: String,
    pub talks: Vec<i64>,
    pub sql: String,
    pub to: String,
    pub undo: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mailbox gives many at once. Each of those that say no time asked the clock for itself, and when that went on in between
    /// the last of them stood on top.
    #[test]
    fn letters_without_a_time_that_come_together_came_at_one_moment() {
        let one = json!({"id": "1", "subject": "Plums", "text": "They are ripe."});
        let all = letters_in(&json!({"mail": vec![one; 20_000]}));
        assert!(all.len() == 20_000 && all.iter().all(|it| it.at == all[0].at));
    }

    /// The store was read, then the session went, and only then it is written here. Who asked from the project where it was
    /// neither gets it now, nor an answer that began before.
    #[test]
    fn what_was_read_before_a_session_moved_does_not_bring_it_back() {
        let dir = tempfile::tempdir().unwrap();
        let inbox = Inbox::open(dir.path());
        let (thing, old, new) = (ThingId::new(), WorkspaceId::new(), WorkspaceId::new());
        let said = Came {
            ext: "1".into(),
            talk: thing.to_string(),
            text: "orchard".into(),
            at: now(),
            mine: true,
            space: Some(old.to_string()),
            ..Came::default()
        };
        let put = |b: &mut Brain| {
            b.feed(AGENTS, Kind::Agent, "Agents", "")?;
            b.put(AGENTS, &[said], None, now())
        };
        inbox.with(put).unwrap();
        let moves = inbox.moves();
        assert!(inbox.same(moves).is_ok());
        assert!(inbox.hears(&News { moved: vec![(thing, new)], ..News::default() }));
        assert!(inbox.same(moves).is_err());
        inbox.places([(thing, old)].into_iter()).unwrap();
        let found = |space: WorkspaceId| {
            inbox.with(|b| b.ask("SELECT count(*) FROM found", "orchard", Some(&space.to_string()))).unwrap().ids
        };
        assert_eq!((found(old), found(new)), (vec![0], vec![1]));
    }

    /// A long talk was written here, and `hears` waited for that on a thread of the engine. What it had just woken stood
    /// behind it: a new window got its welcome, and then nothing for half a minute.
    #[test]
    fn who_waits_for_the_inbox_holds_up_nothing_else() {
        let folder = tempfile::tempdir().unwrap();
        let inbox = Arc::new(Inbox::open(folder.path()));
        for waits in [|it: &Inbox| drop(it.with(|_| Ok(()))), |it: &Inbox| drop(it.says())] {
            let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).build().unwrap();
            let (wakes, woken) = tokio::sync::oneshot::channel();
            let (says, said) = std::sync::mpsc::channel();
            let held = (crate::lock(&inbox.brain), crate::lock(&inbox.saying));
            runtime.spawn(async move {
                woken.await.unwrap();
                says.send(()).unwrap();
            });
            let one = inbox.clone();
            let waiting = runtime.spawn(async move {
                wakes.send(()).unwrap();
                waits(&one);
            });
            let went_on = said.recv_timeout(std::time::Duration::from_secs(5));
            drop(held);
            runtime.block_on(waiting).unwrap();
            assert!(went_on.is_ok(), "what was woken waits for the Inbox too");
        }
    }

    /// Once the first letters of a mailbox had come, 16 MB of the file stayed in memory as long as the engine ran.
    #[test]
    fn letters_that_came_do_not_stay_in_memory() {
        let folder = tempfile::tempdir().unwrap();
        let inbox = Inbox::open(folder.path());
        let words = "Some words that somebody wrote. ".repeat(250);
        let letter = |n: usize| Came {
            ext: format!("e{n}"),
            talk: format!("t{n}"),
            title: format!("Letter {n}"),
            handle: "ann@example.com".into(),
            at: now(),
            text: format!("{n} {words}"),
            ..Came::default()
        };
        let all: Vec<_> = (0..1_500).map(letter).collect();
        let comes = |b: &mut Brain| {
            b.feed("mail:a", Kind::Mail, "a", "")?;
            b.put("mail:a", &all, None, now())
        };
        assert_eq!(inbox.with(comes).unwrap(), all.len());
        // SAFETY: it takes nothing and says a number.
        let holds = unsafe { rusqlite::ffi::sqlite3_memory_used() };
        assert!(holds < 2 << 20, "{holds} bytes");
    }

    #[test]
    fn a_plan_is_used_up_until_its_stretch_begins_anew_and_only_for_whom_it_counts() {
        use nova_model::health::Span;
        let span =
            |model: &str, percent, until| Span { model: model.into(), percent, until: Some(until), minutes: None };
        let plan = |spans| [Used { agent: "claude@2".into(), spans, ..Used::default() }];
        let full = |spans, key: &str| used_up(&plan(spans), key, "claude-haiku-5-5", 100);
        assert!(full(vec![span("", 40, 200), span("", 100, 200)], "claude@2"));
        assert!(full(vec![span("Haiku", 100, 200)], "claude@2"));
        assert!(!full(vec![span("", 100, 200)], "claude"), "another sign-in has room");
        assert!(!full(vec![span("", 100, 100)], "claude@2"), "it began anew");
        assert!(!full(vec![span("", 99, 200), span("Opus", 100, 200)], "claude@2"));
    }
}

/// The system knows from now on that this came from somebody else, and asks before it starts it, as after a download.
#[cfg(windows)]
fn from_outside(file: &std::path::Path) -> std::io::Result<()> {
    let mut mark = file.as_os_str().to_owned();
    mark.push(":Zone.Identifier");
    fs::write(mark, "[ZoneTransfer]\r\nZoneId=3\r\n")
}

#[cfg(target_os = "macos")]
fn from_outside(file: &std::path::Path) -> std::io::Result<()> {
    let mut mark = std::process::Command::new("/usr/bin/xattr");
    let done = mark.args(["-w", "com.apple.quarantine", "0081;00000000;Nova;"]).arg(file).status()?;
    if done.success() { Ok(()) } else { Err(std::io::Error::other("it could not be marked as from outside")) }
}

#[cfg(not(any(windows, target_os = "macos")))]
#[allow(clippy::unnecessary_wraps, reason = "the others can fail")]
fn from_outside(_: &std::path::Path) -> std::io::Result<()> {
    Ok(())
}
