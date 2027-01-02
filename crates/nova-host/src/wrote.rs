//! Letters that the person writes. They lie in the file of the Inbox and not in the work file, as those that came: no agent
//! and no guest gets them. After Send one is held for a moment, in which the person can take it back, and then the program
//! of its mailbox sends it. It never goes twice: what nobody knows about is said, and only the person sends it again.

use crate::{Host, brain::MAILS, given, no};
use nova_brain::Came;
use nova_mcp::{
    client::Fault,
    mailbox::{FILES, HEADS, SENDS},
};
use nova_model::{
    Decided, Ms, No, NoCode, Server,
    brain::{AskBrain, DoFeed, GotBrain},
    files,
    servers::is_address,
    wrote::{Begins, DoLetter, HEAVY, Heads, Paper, Says, Stage, Wrote, address_of, subject, whom},
};
use nova_store::{Keep, now};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{Notify, oneshot},
    task::spawn_blocking,
    time::{sleep, timeout},
};
use uuid::Uuid;

/// What was to go so long ago does not go late: the person has done something else since.
const LATE: Ms = 10 * 60 * 1000;
/// So long until a store that did not take it is asked again.
const REFUSED: Duration = Duration::from_secs(3);
const TRIES: usize = 20;
/// One that went is said to every window for so long.
const TOLD: Ms = 60_000;
/// So long the box waits for its mailbox to say whom a letter names.
const ASKS: Duration = Duration::from_secs(6);
/// The longest letter, in bytes.
const LONG: usize = 1 << 20;

#[derive(Default)]
pub struct Letters {
    /// Begun, and nobody has written in them yet. Nothing of these outlives this engine.
    begun: Mutex<HashMap<Uuid, Wrote>>,
    /// Something is to go, or is not any more.
    held: Notify,
    /// Of each letter with which something is being done, when the last of it is over. With no number: of all that came in.
    turns: Mutex<HashMap<Uuid, oneshot::Receiver<()>>>,
}

/// What is to be waited for, and what ends when this is over.
type Turn = (Option<oneshot::Receiver<()>>, oneshot::Sender<()>);

fn late(words: &str) -> No {
    no(NoCode::Late, words)
}

fn wrong(words: impl Into<String>) -> No {
    no(NoCode::Invalid, words.into())
}

/// Why it cannot go as it is.
fn check(it: &Wrote) -> Result<(), No> {
    let Says { to, cc, bcc, text, .. } = &it.says;
    let mut all = to.iter().chain(cc).chain(bcc).peekable();
    if all.peek().is_none() {
        return Err(wrong("Add a recipient."));
    }
    if let Some(who) = all.find(|who| !is_address(&address_of(who))) {
        return Err(wrong(format!("{who} isn't an email address.")));
    }
    if text.len() > LONG {
        return Err(wrong("This email is too long."));
    }
    if it.comes { Err(late("Attachments are still loading.")) } else { Ok(()) }
}

/// The words of the letter that goes on, under those of the person.
fn quotes(heads: &Heads, who: &str, about: &str, text: &str) -> String {
    let from = if heads.sender.is_empty() { who } else { &heads.sender };
    let mut all = format!("\n\nFrom: {from}\n");
    if !heads.date.is_empty() {
        all += &format!("Date: {}\n", heads.date);
    }
    all += &format!("Subject: {about}\n");
    if !heads.to.is_empty() {
        all += &format!("To: {}\n", heads.to.join(", "));
    }
    all + "\n" + text.trim_end()
}

/// What of the letter does not go on with it.
fn lacks_of(came: &Value) -> String {
    let files = match came["nameless"].as_u64().unwrap_or_default() {
        0 => String::new(),
        1 => "One unnamed file isn't included.".into(),
        n => format!("{n} unnamed files aren't included."),
    };
    let words = if came["cut"] == true { "This email is very long. Only the beginning is shown." } else { "" };
    [words, &files].into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(" ")
}

/// To whom it goes, as the letter before it says.
fn names(it: &mut Wrote, mine: bool, heads: &Heads, server: &Server) {
    (it.says.to, it.says.cc) = whom(it.begins, mine, heads, server.reach.mailbox().unwrap_or_default());
    let (sender, back) = (address_of(&heads.sender), heads.from.first().map(|it| address_of(it)));
    if !mine && !sender.is_empty() && back.is_some_and(|it| it != sender) {
        it.elsewhere = sender;
    }
}

/// Sends what was held for long enough.
pub async fn sends(host: Arc<Host>) {
    host.lost_letters();
    loop {
        let Ok(all) = host.inbox.with(|b| b.wrote()) else {
            sleep(REFUSED).await;
            continue;
        };
        let held = all.iter().filter_map(|it| if let Stage::Holds(at) = it.stage { Some((at, it.id)) } else { None });
        let Some((at, id)) = held.min() else {
            host.letters.held.notified().await;
            continue;
        };
        let wait = at - now();
        let undo = host.limits.undo.as_millis() as Ms;
        if wait > undo || wait < -LATE {
            // The clock was set back, or the computer slept. What the person sees counts from now, or is a draft again.
            let done = host.changes_letter(id, |it| {
                match it.stage {
                    Stage::Holds(then) if then == at && wait > 0 => it.stage = Stage::Holds(now() + undo),
                    Stage::Holds(then) if then == at => {
                        it.stage = Stage::Draft;
                        it.wrong = "This computer was asleep. The email is back in your drafts.".into();
                    }
                    _ => {}
                }
                Ok(())
            });
            host.waits_now();
            if done.is_err() {
                sleep(REFUSED).await;
            }
            continue;
        }
        if wait > 0 {
            _ = timeout(Duration::from_millis(wait.unsigned_abs()), host.letters.held.notified()).await;
            continue;
        }
        if !host.sends_letter(id).await {
            sleep(REFUSED).await;
        }
    }
}

impl Host {
    /// What was in the middle of it when the engine ended.
    fn lost_letters(self: &Arc<Self>) {
        // Files that were being copied. Those of a letter lie in its folder.
        for it in fs::read_dir(self.folder.join("letters")).into_iter().flatten().flatten() {
            if it.file_type().is_ok_and(|it| it.is_file()) {
                _ = fs::remove_file(it.path());
            }
        }
        _ = self.inbox.with(|b| {
            for mut it in b.wrote()? {
                let came = std::mem::take(&mut it.comes);
                if came {
                    it.wrong = "The attachments are missing because Nova closed while loading them.".into();
                }
                match it.stage {
                    Stage::Goes => it.stage = Stage::Unknown,
                    Stage::Holds(at) if at < now() - LATE => {
                        it.stage = Stage::Draft;
                        it.wrong = "It wasn't sent because Nova wasn't running.".into();
                    }
                    Stage::Sent(_) => {
                        b.drops_letter(&it.id.to_string())?;
                        continue;
                    }
                    _ if came => {}
                    _ => continue,
                }
                b.keeps_letter(&it)?;
            }
            Ok(())
        });
    }

    /// Those that every window of the person shows.
    pub fn wrote(&self) -> Result<Vec<Wrote>, No> {
        let mut all = self.inbox.with(|b| b.wrote())?;
        all.retain(|it| !matches!(it.stage, Stage::Sent(at) if at < now() - TOLD));
        Ok(all)
    }

    fn letter_folder(&self, id: Uuid) -> PathBuf {
        self.folder.join("letters").join(id.simple().to_string())
    }

    fn mailbox_of(self: &Arc<Self>, feed: &str) -> Result<Server, No> {
        let all = self.inbox.calls.servers(self, |it| it.reach.mailbox().is_some());
        let all = all.map_err(|e| no(NoCode::Failed, e.to_string()))?;
        let it = all.into_iter().find(|it| feed.strip_prefix(MAILS) == Some(&*it.id.to_string()));
        it.ok_or_else(|| no(NoCode::Missing, "Its mailbox is no longer connected."))
    }

    async fn calls_mailbox(self: &Arc<Self>, it: &Server, what: &str, given: &Value) -> Result<Value, Fault> {
        let client = self.inbox.calls.client(self, it).await.map_err(Fault::Says)?;
        let came = self.inbox.calls.call(it, &client, what, given).await?;
        Ok(crate::decisions::calls::body(&came))
    }

    /// Changes the one with this name, in one moment. Nothing: there is none.
    fn changes_letter<T>(&self, id: Uuid, does: impl FnOnce(&mut Wrote) -> Result<T, No>) -> Result<T, No> {
        let mut begun = crate::lock(&self.letters.begun);
        self.inbox.with(|b| {
            let had = match begun.get(&id) {
                Some(it) => Some(it.clone()),
                None => b.writes(&id.to_string())?,
            };
            let Some(mut it) = had else { return Ok(Err(no(NoCode::Missing, "This email no longer exists."))) };
            let was = it.clone();
            let done = does(&mut it);
            if done.is_ok() && it != was {
                // A window goes by it which of two answers is the newer one.
                it.at = now().max(was.at + 1);
                b.keeps_letter(&it)?;
                begun.remove(&id);
            }
            Ok(done)
        })?
    }

    pub async fn does_letter(self: &Arc<Self>, it: DoLetter) -> Result<GotBrain, No> {
        if let DoLetter::Begin { id, feed, begins, talk } = it {
            return self.begins_letter(id, feed, begins, talk).await.map(|it| GotBrain::Letter(Box::new(it)));
        }
        let (host, says, id) = (self.clone(), !matches!(it, DoLetter::Keep { .. }), it.id());
        let done = spawn_blocking(move || {
            host.writes_letter(it)?;
            let begun = crate::lock(&host.letters.begun).get(&id).cloned();
            begun.map_or_else(|| host.inbox.with(|b| b.writes(&id.to_string())), |it| Ok(Some(it)))
        });
        let it = done.await.unwrap_or_else(|_| Err(no(NoCode::Failed, "Nova couldn't save this email.")))?;
        if says {
            self.letters.held.notify_one();
            self.waits_now();
        }
        Ok(it.map_or(GotBrain::Well, |it| GotBrain::Letter(Box::new(it))))
    }

    fn writes_letter(self: &Arc<Self>, it: DoLetter) -> Result<(), No> {
        let gone = || late("It was already sent.");
        match it {
            DoLetter::Begin { .. } => Ok(()),
            DoLetter::Keep { id, says } => self.changes_letter(id, |it| match it.stage {
                Stage::Draft | Stage::Unknown => {
                    it.says = says;
                    Ok(())
                }
                _ => Err(gone()),
            }),
            DoLetter::From { id, feed } => {
                self.mailbox_of(&feed)?;
                self.changes_letter(id, |it| match it.stage {
                    Stage::Draft | Stage::Unknown if it.begins == Begins::New => {
                        it.feed = feed;
                        Ok(())
                    }
                    _ => Err(late("A reply is sent from the mailbox that received the email.")),
                })
            }
            DoLetter::Send { id, says } => {
                let until = now() + self.limits.undo.as_millis() as Ms;
                self.changes_letter(id, |it| match it.stage {
                    // The second press on it changes nothing, unless the line broke in between and there are other words.
                    Stage::Holds(_) if it.says == says => Ok(()),
                    Stage::Draft | Stage::Unknown | Stage::Holds(_) => {
                        it.says = says;
                        check(it)?;
                        it.stage = Stage::Holds(until);
                        it.wrong.clear();
                        it.lacks.clear();
                        Ok(())
                    }
                    _ => Ok(()),
                })
            }
            DoLetter::Back(id) => self.changes_letter(id, |it| match it.stage {
                Stage::Goes | Stage::Sent(_) => Err(gone()),
                _ => {
                    it.stage = Stage::Draft;
                    Ok(())
                }
            }),
            DoLetter::Drop(id) => {
                crate::lock(&self.letters.begun).remove(&id);
                self.inbox.with(|b| match b.writes(&id.to_string())?.map(|it| it.stage) {
                    Some(Stage::Goes) => Ok(Err(gone())),
                    _ => {
                        b.drops_letter(&id.to_string())?;
                        b.forgets().map(Ok)
                    }
                })??;
                _ = fs::remove_dir_all(self.letter_folder(id));
                Ok(())
            }
            DoLetter::File { id, path, gift } => {
                let from = PathBuf::from(path);
                let done = self.takes_file(id, &from);
                if gift {
                    self.ends_gift(&from);
                }
                done
            }
            DoLetter::NoFile { id, name } => {
                self.changes_letter(id, |it| match it.stage {
                    Stage::Draft | Stage::Unknown => {
                        it.files.retain(|it| it.name != name);
                        Ok(())
                    }
                    _ => Err(gone()),
                })?;
                _ = fs::remove_file(self.letter_folder(id).join(given::plain(&name)));
                Ok(())
            }
        }
    }

    /// Nova takes a copy: what the person does with theirs afterwards changes nothing of the letter.
    fn takes_file(self: &Arc<Self>, id: Uuid, from: &Path) -> Result<(), No> {
        let called = from.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
        let cannot = |_| no(NoCode::Failed, format!("Nova can't read {called}."));
        let about = fs::metadata(from).map_err(cannot)?;
        if !about.is_file() {
            return Err(wrong(format!("{called} is a folder. You can only attach files.")));
        }
        let folder = self.letter_folder(id);
        let holds = |it: &Wrote| {
            if !matches!(it.stage, Stage::Draft | Stage::Unknown) {
                return Err(late("It was already sent."));
            }
            if it.files.iter().map(|it| it.size).sum::<u64>() + about.len() > HEAVY {
                return Err(wrong(format!("{called} makes this email larger than the 25 MB limit.")));
            }
            Ok(())
        };
        // One that it does not take is not copied at all.
        self.changes_letter(id, |it| holds(it))?;
        // Beside the letter: while a large one is copied the Inbox waits for nothing.
        let part = self.folder.join("letters").join(format!("part-{}", Uuid::now_v7().simple()));
        fs::create_dir_all(self.folder.join("letters")).map_err(cannot)?;
        let copied = fs::copy(from, &part).map_err(cannot);
        let done = copied.and_then(|size| {
            self.changes_letter(id, |it| {
                holds(it)?;
                let plain = given::plain(&called);
                let (stem, end) = plain.rfind('.').filter(|at| *at > 0).map_or((&*plain, ""), |at| plain.split_at(at));
                let name = std::iter::once(plain.clone())
                    .chain((2..).map(|n| format!("{stem} {n}{end}")))
                    .find(|name| {
                        // The disk knows which spellings are one name to it.
                        it.files.iter().all(|had| !had.name.eq_ignore_ascii_case(name)) && !folder.join(name).exists()
                    })
                    .unwrap_or_default();
                fs::create_dir_all(&folder).map_err(cannot)?;
                fs::rename(&part, folder.join(&name)).map_err(cannot)?;
                it.files.push(Paper { name, size });
                Ok(())
            })
        });
        if done.is_err() {
            _ = fs::remove_file(part);
        }
        done
    }

    /// What came from another computer lies in a folder of its own. Directly in `pasted` lie the pictures of all talks.
    fn ends_gift(&self, from: &Path) {
        if let Some(own) = from.parent().filter(|it| it.parent() == Some(&*self.folder.join("pasted"))) {
            _ = fs::remove_dir_all(own);
        }
    }

    async fn begins_letter(
        self: &Arc<Self>,
        id: Uuid,
        feed: String,
        begins: Begins,
        talk: Option<i64>,
    ) -> Result<Wrote, No> {
        let had = crate::lock(&self.letters.begun).get(&id).cloned();
        if let Some(it) = had.map_or_else(|| self.inbox.with(|b| b.writes(&id.to_string())), |it| Ok(Some(it)))? {
            let asks = !it.lacks.is_empty() && !it.comes && matches!(it.stage, Stage::Draft | Stage::Unknown);
            return if asks { self.fills_letter(it).await } else { Ok(it) };
        }
        let mut it = Wrote { id, feed, begins, at: now(), ..Wrote::default() };
        let talk = talk.filter(|_| begins != Begins::New);
        let mut goes_on = None;
        if let Some(talk) = talk {
            let last = self.inbox.with(|b| b.last_letter(talk, begins != Begins::Forward))?;
            let last = last.ok_or_else(|| no(NoCode::Missing, "This email no longer exists."))?;
            it.feed.clone_from(&last.feed);
            let server = self.mailbox_of(&it.feed)?;
            let heads = self.heads_of(&server, &last.ext).await;
            if heads.is_none() || begins == Begins::Forward {
                it.lacks.clone_from(&last.ext);
            }
            // What is known here is there also without its mailbox, and the person can write.
            let known = heads.clone().unwrap_or_else(|| Heads {
                from: if last.mine { vec![] } else { vec![last.who.clone()] },
                before: vec![last.ext.clone()],
                ..Heads::default()
            });
            let about = if known.subject.is_empty() { &last.title } else { &known.subject };
            it.says.subject = subject(begins, about);
            if begins == Begins::Forward {
                it.says.text = quotes(&known, &last.who, about, &last.text);
                it.comes = heads.is_some();
                goes_on = heads.is_some().then(|| (server, last.ext));
            } else {
                it.talk = Some(talk);
                it.says.text = self.drafted(talk);
                it.before.clone_from(&known.before);
                if heads.is_some() || begins == Begins::Answer {
                    names(&mut it, last.mine, &known, &server);
                }
            }
            if heads.is_none() {
                let what = match begins {
                    Begins::Forward => ", so the attachments are missing.",
                    _ if it.says.to.is_empty() => ". Add a recipient, or try again.",
                    _ => ". It will be sent to the sender's address, even if replies should go to a different one.",
                };
                it.wrong = format!("The mailbox isn't responding{what}");
            }
        } else {
            self.mailbox_of(&it.feed)?;
        }
        if let Some((server, ext)) = goes_on {
            self.inbox.with(|b| b.keeps_letter(&it))?;
            let host = self.clone();
            tokio::spawn(async move { host.brings_files(id, &server, &ext).await });
        } else {
            crate::lock(&self.letters.begun).insert(id, it.clone());
        }
        Ok(it)
    }

    /// What the letter before it says of whom it is from and to. Nothing: its mailbox does not answer in time.
    async fn heads_of(self: &Arc<Self>, server: &Server, ext: &str) -> Option<Heads> {
        let asked = timeout(ASKS, self.calls_mailbox(server, HEADS, &json!({"id": ext}))).await;
        serde_json::from_value(asked.ok()?.ok()?).ok()
    }

    /// What its mailbox did not say when it was begun. What the person wrote meanwhile stands.
    async fn fills_letter(self: &Arc<Self>, it: Wrote) -> Result<Wrote, No> {
        let server = self.mailbox_of(&it.feed)?;
        if it.begins == Begins::Forward {
            let it = self.changes_letter(it.id, |it| {
                it.comes = !it.lacks.is_empty();
                it.wrong.clear();
                Ok(it.clone())
            })?;
            if !it.comes {
                return Ok(it);
            }
            let (host, id, ext) = (self.clone(), it.id, it.lacks.clone());
            tokio::spawn(async move { host.brings_files(id, &server, &ext).await });
            return Ok(it);
        }
        let heads = self.heads_of(&server, &it.lacks).await;
        let heads = heads.ok_or_else(|| no(NoCode::Failed, "The mailbox isn't responding. Try again."))?;
        self.changes_letter(it.id, |it| {
            // The press on Send came first: it goes to whom the box showed then.
            if it.lacks.is_empty() {
                return Ok(it.clone());
            }
            let own = address_of(server.reach.mailbox().unwrap_or_default());
            let from = if heads.sender.is_empty() { heads.from.first() } else { Some(&heads.sender) };
            let from = from.map(|it| address_of(it)).unwrap_or_default();
            // Only who wrote it stands there, as long as nobody named another one.
            let Says { to, cc, bcc, .. } = &mut it.says;
            if cc.is_empty() && bcc.is_empty() && to.iter().all(|it| address_of(it) == from) {
                to.clear();
                names(it, from == own, &heads, &server);
            }
            it.before.clone_from(&heads.before);
            it.lacks.clear();
            it.wrong.clear();
            Ok(it.clone())
        })
    }

    /// The answer that Nova wrote to it before anybody asked. It lies in the box, and only the person sends it.
    fn drafted(self: &Arc<Self>, talk: i64) -> String {
        let card = self.letters_of().ok().and_then(|all| all.get(&talk)?.last().copied());
        let card = card.and_then(|id| self.write(Keep::Soon, |w| w.decision(id)).ok().flatten());
        card.filter(|it| it.state == Decided::Open).map(|it| it.draft).unwrap_or_default()
    }

    /// The files that lie in a letter which goes on to somebody else.
    async fn brings_files(self: &Arc<Self>, id: Uuid, server: &Server, ext: &str) {
        let folder = self.letter_folder(id);
        // What an earlier try left is no file of this letter.
        _ = self.changes_letter(id, |it| {
            // The disk can give a name back in another spelling than it got.
            let own: Vec<_> = it.files.iter().filter_map(|it| files::real(folder.join(&it.name)).ok()).collect();
            for lies in fs::read_dir(&folder).into_iter().flatten().flatten() {
                if files::real(lies.path()).is_ok_and(|it| !own.contains(&it)) {
                    _ = fs::remove_file(lies.path());
                }
            }
            Ok(())
        });
        let came = self.calls_mailbox(server, FILES, &json!({"id": ext, "folder": folder})).await;
        let done = self.changes_letter(id, |it| {
            it.comes = false;
            match came {
                Ok(came) => {
                    it.lacks.clear();
                    it.note = lacks_of(&came);
                    it.files.extend(serde_json::from_value::<Vec<Paper>>(came["files"].clone()).unwrap_or_default());
                }
                Err(fault) => it.wrong = format!("The attachments are missing. {}", fault.words()),
            }
            Ok(())
        });
        if done.is_err() {
            // Nobody wanted it any more meanwhile.
            _ = fs::remove_dir_all(folder);
        }
        self.waits_now();
    }

    /// What the person does happens in the order in which they did it. With a letter that they write, so that a file before Send
    /// goes with it, and with what came in: a way back goes out right after the press, and of two presses on a switch the
    /// last one counts.
    pub(crate) fn inbox_turn(&self, it: &AskBrain) -> Option<Turn> {
        let of = match it {
            AskBrain::Letter(it) => it.id(),
            AskBrain::Do { .. }
            | AskBrain::Undo(_)
            | AskBrain::Back(_)
            | AskBrain::Worth { .. }
            // Not one that looks for a folder: on a computer that is away that takes long, and all the others would wait.
            | AskBrain::Feed {
                does: DoFeed::On(_) | DoFeed::Agents(_) | DoFeed::Asks(_) | DoFeed::Messages, ..
            } => Uuid::nil(),
            _ => return None,
        };
        let mut all = crate::lock(&self.letters.turns);
        all.retain(|_, it| matches!(it.try_recv(), Err(oneshot::error::TryRecvError::Empty)));
        let (ends, next) = oneshot::channel();
        Some((all.insert(of, next), ends))
    }

    /// False: nothing was done with it, because the store does not take that it goes.
    async fn sends_letter(self: &Arc<Self>, id: Uuid) -> bool {
        // An update waits as long as this. When the engine leaves already, the next one sends it.
        let Some(_works) = self.core().working() else { return false };
        let goes = self.changes_letter(id, |it| {
            if !matches!(it.stage, Stage::Holds(at) if at <= now()) {
                return Err(late("Canceled."));
            }
            it.stage = Stage::Goes;
            Ok(it.clone())
        });
        let it = match goes {
            Ok(it) => it,
            Err(no) => return no.code != NoCode::Failed,
        };
        self.waits_now();
        let (went, server) = match self.mailbox_of(&it.feed) {
            Ok(server) => {
                let folder = self.letter_folder(id);
                let files: Vec<_> =
                    it.files.iter().map(|it| json!({"name": it.name, "path": folder.join(&it.name)})).collect();
                let Says { to, cc, bcc, subject, text } = &it.says;
                let given = json!({"id": ext_of(&it, &server), "to": to, "cc": cc, "bcc": bcc, "subject": subject,
                    "text": text, "before": it.before, "files": files});
                (self.calls_mailbox(&server, SENDS, &given).await, Some(server))
            }
            Err(no) => (Err(Fault::Says(no.words)), None),
        };
        let stage = match &went {
            Ok(_) => Stage::Sent(now()),
            Err(Fault::Lost(_)) => Stage::Unknown,
            Err(_) => Stage::Draft,
        };
        let wrong = match went {
            Err(fault @ (Fault::Says(_) | Fault::SignIn)) => fault.words(),
            _ => String::new(),
        };
        // At once, and not with the next look: what one sent stands in its talk.
        if let (Stage::Sent(at), Some(server)) = (stage, &server) {
            self.is_sent(&it, server, at);
        }
        let notes = |it: &mut Wrote| {
            it.stage = stage;
            if matches!(stage, Stage::Sent(_)) {
                // They lie in its talk from now on, as with every letter that was sent.
                it.says.text.clear();
                it.files.clear();
            }
            it.wrong.clone_from(&wrong);
            Ok(())
        };
        // Else it stands there as going until the next start, and nobody would know that it went.
        for _ in 0..TRIES {
            if !self.changes_letter(id, notes).is_err_and(|no| no.code == NoCode::Failed) {
                break;
            }
            sleep(REFUSED).await;
        }
        if matches!(stage, Stage::Sent(_)) {
            _ = fs::remove_dir_all(self.letter_folder(id));
            _ = self.inbox.with(|b| b.forgets());
        }
        self.waits_now();
        true
    }

    fn is_sent(self: &Arc<Self>, it: &Wrote, server: &Server, at: Ms) {
        let ext = ext_of(it, server);
        let to = it.says.to.iter().chain(&it.says.cc).chain(&it.says.bcc).map(|it| address_of(it)).collect();
        _ = self.inbox.with(|b| {
            let talk = it.talk.map(|id| b.named(id)).transpose()?.flatten();
            let came = Came {
                talk: talk.map_or_else(|| ext.clone(), |it| it.1),
                ext,
                title: it.says.subject.clone(),
                mine: true,
                to,
                at,
                text: it.says.text.clone(),
                seen: true,
                ..Came::default()
            };
            b.put(&it.feed, &[came], None, now())
        });
        // Nobody waits there any more.
        self.closes(it.talk.as_slice());
    }

    /// One of which nobody knew whether it went lies among what was sent now.
    pub fn found_letters(self: &Arc<Self>) {
        let all = self.inbox.with(|b| b.wrote()).unwrap_or_default();
        for it in all.iter().filter(|it| it.stage == Stage::Unknown) {
            let Ok(server) = self.mailbox_of(&it.feed) else { continue };
            if self.inbox.with(|b| b.has_sent(&it.feed, &ext_of(it, &server))).unwrap_or(false) {
                _ = self.changes_letter(it.id, |it| {
                    it.stage = Stage::Sent(now());
                    it.says.text.clear();
                    it.files.clear();
                    Ok(())
                });
                _ = fs::remove_dir_all(self.letter_folder(it.id));
            }
        }
    }
}

/// What it is called in every mailbox. With the same name it is the same letter there, also when it went twice.
fn ext_of(it: &Wrote, server: &Server) -> String {
    let own = server.reach.mailbox().unwrap_or_default();
    format!("{}@{}", it.id, own.rsplit('@').next().unwrap_or_default())
}
