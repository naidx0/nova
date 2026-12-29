//! What comes from outside of Nova. A `Source` says what needs the person there now, and does what they press.
//!
//! **What goes out goes out once.** The press writes it down in its own transaction. Before it leaves it is marked as
//! begun. When nobody can say how that ended, because the host died or the line broke, the source looks there whether it
//! happened. It is never sent a second time by itself: if it did not happen, the card stands again and says so.

use super::{BEHIND, Behind, Deed, ERRAND, Errand, behind, calls::words, done, letters, put_card, sort};
use crate::{Host, health, routines};
use nova_model::{
    Decided, Decision, DecisionId, Does, Kind, LOOKS, MAIL, Ms, Rule, SERVICES, ServerId, Way, WorkspaceId,
};
use nova_store::{Keep, Result, Write, now};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, fs, path::Path, sync::Arc, time::Duration};
use tokio::{task::spawn_blocking, time::timeout};
use uuid::Uuid;

/// Under this name the store keeps what a source wants to remember.
const SOURCE: &str = "source";

/// Its calls may take long and run where nobody waits for them.
pub trait Source: Send + Sync {
    fn name(&self) -> &'static str;
    /// How often to look, while a window is open and while none is.
    fn every(&self) -> (Duration, Duration);
    /// Everything that needs the person there now. `memory` is its own, and nothing at the first time.
    fn watch(&self, rules: &[Rule], memory: &mut Value) -> std::result::Result<Seen, Cannot>;
    /// What the same words there would be counted as before they go out, so that `happened` can tell.
    fn before(&self, _: &Out) -> std::result::Result<usize, String> {
        Ok(0)
    }
    /// Save any evidence needed after a restart alongside the instruction that is about to leave.
    fn prepare(&self, out: Out) -> std::result::Result<(Out, usize), String> {
        self.before(&out).map(|before| (out, before))
    }
    /// Does it, once. An error says why not, or that nobody knows.
    fn answer(&self, _: &Out) -> std::result::Result<(), String> {
        Err("Nova only reads there.".into())
    }
    /// A service can accept a write before it is visible to reads.
    fn submit(&self, out: &Out) -> std::result::Result<There, String> {
        self.answer(out).map(|()| There::Yes)
    }
    /// Whether it is so there. `before` is what that call gave. An error: ask again.
    fn happened(&self, _: &Out, _before: usize) -> std::result::Result<There, String> {
        Ok(There::No)
    }
    /// So long can something that was begun still be on its way after this program ended.
    fn lasts(&self) -> Duration {
        Duration::ZERO
    }
    /// The command with which one signs in.
    fn sign_in(&self) -> Option<&'static str> {
        None
    }

    /// Whether somebody is signed in there, as its program says when it is asked. Nothing: it is no part of its own.
    fn stands(&self) -> Option<health::Seen> {
        None
    }

    /// Everything there that concerns the person, for the Inbox. Nothing: it gives that along with its look, or has none.
    fn brings(&self) -> Option<Vec<nova_brain::Came>> {
        None
    }

    /// The pull request at this address, as it stands there now.
    fn pull(&self, _url: &str) -> Option<nova_model::brain::Pull> {
        None
    }

    /// All of a letter that goes by this address, when it can be had without changing anything there.
    fn whole(&self, _to: &str) -> Option<String> {
        None
    }
}

/// What became of something that went out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum There {
    Yes,
    No,
    /// So many of so many.
    Some(usize, usize),
    /// And nobody will ever know.
    Unknown,
}

impl From<bool> for There {
    fn from(is: bool) -> Self {
        if is { Self::Yes } else { Self::No }
    }
}

/// What a source found.
#[derive(Default)]
pub struct Seen {
    pub all: Vec<Found>,
    /// Nothing is missing: what is not in it is over.
    pub whole: bool,
    /// Keys of what nobody can say anything about now. What stood stands.
    pub unsure: Vec<String>,
}

pub struct Found {
    /// The same for the same thing every time.
    pub key: String,
    /// Another one when it is worth asking again.
    pub mark: String,
    pub card: Decision,
    pub(super) deeds: Vec<Deed>,
    /// An agent could look at it with these words, in the project of this repository or of this name.
    pub helper: Option<(String, String)>,
    /// Where the person's own words go, when that is not the address of the card.
    pub to: Option<String>,
    /// When it came there. Nothing: just now.
    pub at: Option<Ms>,
}

impl Found {
    pub(super) fn new(key: String, card: Decision, deeds: Vec<Deed>) -> Self {
        Self { key, mark: String::new(), card, deeds, helper: None, to: None, at: None }
    }
}

pub enum Cannot {
    /// Its program is not on this computer.
    NotHere,
    SignedOut,
    /// Not now.
    Look,
}

/// Something that leaves this computer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Out {
    /// Exactly the commit that the person saw.
    Merge {
        url: String,
        sha: String,
        how: String,
    },
    Say {
        url: String,
        text: String,
    },
    /// Exactly the commit that the person saw.
    Approve {
        id: String,
        sha: String,
    },
    /// Of these runs what failed.
    Rerun {
        repo: String,
        runs: Vec<String>,
    },
    /// Only from the state the person saw. Undo swaps the two states.
    Set {
        url: String,
        was: String,
        to: String,
        back: bool,
    },
}

impl Out {
    /// The way back from a state.
    pub fn back(&self) -> Self {
        let Self::Set { url, was, to, .. } = self else { return self.clone() };
        Self::Set { url: url.clone(), was: to.clone(), to: was.clone(), back: true }
    }

    /// What the card says once it is there, and when it is not.
    fn says(&self) -> [&'static str; 2] {
        match self {
            Self::Merge { .. } => ["It is merged.", "It was not merged."],
            Self::Say { .. } => ["Your words are there.", "This was not sent."],
            Self::Approve { .. } => ["You approved it.", "It was not approved."],
            Self::Rerun { .. } => ["It runs again.", "It was not run again."],
            Self::Set { back: false, .. } => ["", "This was not done there."],
            Self::Set { back: true, .. } => ["", "This was not put back."],
        }
    }
}

/// How far something that goes out is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Going {
    pub decision: DecisionId,
    pub source: String,
    pub out: Out,
    /// When it left, and what `before` said then.
    pub began: Option<(i64, usize)>,
    /// What the program said when it did not work.
    pub said: String,
}

/// So long somebody may take in the browser. Later nobody knows any more what they pressed.
const ALLOW: Ms = 10 * 60 * 1000;

/// Something that was pressed and goes when its service lets Nova.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Held {
    decision: DecisionId,
    pub service: ServerId,
    out: Out,
    /// What the person had read.
    read: (String, String),
    pub until: Ms,
}

/// Nothing leaves before the browser is back with the Allow of the service.
pub fn waits(w: &mut Write, mut card: Decision, service: ServerId, out: Out) -> Result<()> {
    card.came = "Press Allow, and it goes by itself.".into();
    let read = (card.title.clone(), card.why.clone());
    let it = Held { decision: card.id, service, out, read, until: w.now + ALLOW };
    // A second press takes the place of the first.
    super::errand(w, card.id.0, &Errand::Held(it))?;
    w.put_decision(card)
}

/// The browser is back, or nobody was there in time. It goes, or its card stands there with the words in it and says why.
pub fn held(w: &mut Write, id: Uuid, it: Held) -> Result<()> {
    done(w, id)?;
    let Some(mut card) = w.decision(it.decision)?.filter(|card| card.state == Decided::Open) else { return Ok(()) };
    let takes = w.now < it.until && w.server(it.service)?.is_some_and(|it| it.takes());
    let choice = behind(w, card.id)?.deeds.iter().position(|deed| matches!(deed, Deed::Out(out) if *out == it.out));
    let still = (&card.title, &card.why) == (&it.read.0, &it.read.1);
    card.busy = takes && still && (choice.is_some() || matches!(it.out, Out::Say { .. }));
    if card.busy {
        if let Some(choice) = choice {
            card.state = Decided::Chosen { choice: choice as u32, at: w.now };
        }
        card.came.clear();
        goes(w, card.id, &card.source, it.out)?;
    } else {
        let why = if takes { "It is not as you read it any more." } else { "Nobody pressed Allow." };
        card.came = if choice.is_some() { why.into() } else { format!("{} {why}", it.out.says()[1]) };
        if let Out::Say { text, .. } = it.out {
            card.draft = text;
        }
    }
    w.put_decision(card)
}

/// The service did not let Nova, so nothing that waited for it goes.
pub fn nothing_goes(w: &mut Write, service: ServerId) -> Result<()> {
    for (id, it) in w.all_kept::<Errand>(ERRAND)? {
        match it {
            Errand::Held(it) if it.service == service => held(w, id, it)?,
            _ => {}
        }
    }
    Ok(())
}

fn id_of(source: &str, key: &str) -> DecisionId {
    DecisionId(Uuid::new_v5(&Uuid::NAMESPACE_OID, format!("nova {source} {key}").as_bytes()))
}

/// Words from outside, for one line: no breaks, nothing that turns the direction or cannot be seen, and not too long.
pub fn clean(words: &str, most: usize) -> String {
    let odd = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
    };
    let words: String = words.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !odd(*c)).collect();
    let words = words.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ").replace('"', "'");
    match words.char_indices().nth(most) {
        Some((at, _)) => format!("{}...", words[..at].trim_end()),
        None => words,
    }
}

/// Looks now and then, and when a window comes.
pub async fn watch(host: Arc<Host>, source: Arc<dyn Source>) {
    let mut asked = host.control.looks.subscribe();
    loop {
        asked.mark_unchanged();
        // A disk that is full now: it is tried again next time.
        let _ = look(&host, &source).await;
        let (near, far) = source.every();
        let empty = host.core().windows.is_empty();
        // Windows that come and go do not make it look all the time.
        tokio::time::sleep(near.min(Duration::from_secs(10))).await;
        let _ = timeout(if empty { far } else { near }, asked.changed()).await;
    }
}

async fn look(host: &Arc<Host>, source: &Arc<dyn Source>) -> Result<()> {
    let name = source.name();
    let id = Uuid::new_v5(&Uuid::NAMESPACE_OID, format!("nova source {name}").as_bytes());
    let (rules, before) =
        host.write(Keep::Soon, |w| Ok((w.rules()?, w.kept::<Value>(SOURCE, id)?.unwrap_or_default())))?;
    let (its, mut memory) = (source.clone(), before.clone());
    let looked = spawn_blocking(move || (its.watch(&rules, &mut memory), memory)).await;
    let Some((seen, memory)) = crate::loops::joined(looked) else { return Ok(()) };
    match seen {
        Ok(seen) => {
            // The cursor must never outlive a failed card write. Most looks only move the cursor.
            let save = |w: &mut Write| {
                if memory != before {
                    w.keep(SOURCE, id, Some(&memory))?;
                }
                Ok(())
            };
            let changed = host.write(Keep::Soon, |w| {
                let changed = differs(w, name, &seen)?;
                if !changed {
                    save(w)?;
                }
                Ok(changed)
            })?;
            if changed {
                host.write(Keep::Disk, |w| {
                    sync(w, name, seen)?;
                    save(w)
                })?;
            }
        }
        // One who never used it here is not told that they do not use it.
        Err(Cannot::SignedOut) if !before.is_null() => host.write(Keep::Disk, |w| signed_out(w, &**source))?,
        Err(_) => {}
    }
    Ok(())
}

fn out_card(name: &str) -> DecisionId {
    id_of("trouble", name)
}

fn signed_out(w: &mut Write, source: &dyn Source) -> Result<()> {
    let id = out_card(source.name());
    // Also when the person said to leave it. It comes again only after it worked in between.
    if w.decision(id)?.is_some_and(|card| !matches!(card.state, Decided::Passed { .. })) {
        return Ok(());
    }
    let title = "GitHub's program is not signed in";
    let why = "Nova sees no reviews, checks and pull requests until you sign in again.";
    let mut card = Decision::new(id, "trouble", title, why, w.now);
    let sign = source.sign_in().map(|c| Way::new("Sign in", Does::Open(Kind::Terminal { shell: Some(c.into()) })));
    card.from = "GitHub".into();
    card.choices = sign.into_iter().chain([Way::new("Leave it", Does::Back)]).collect();
    w.put_decision(card)
}

/// What a card would look like now, beside what only this side knows. Nothing when it stays as it is.
fn next(w: &Write, name: &str, found: &Found) -> Result<Option<(Decision, Behind, bool)>> {
    let id = id_of(name, &found.key);
    let (before, old) = (w.decision(id)?, behind(w, id)?);
    let mut card = Decision { id, made: found.at.unwrap_or(w.now).min(w.now), ..found.card.clone() };
    let mut deeds = found.deeds.clone();
    if let Some((name, text)) = &found.helper {
        let (does, deed) = match place(w, name)? {
            Some(workspace) => (Does::Back, Deed::Start { workspace, text: text.clone(), thing: None }),
            None => (Does::Which, Deed::Where { name: name.clone(), text: text.clone() }),
        };
        // The first answer of what came in is that it is seen.
        let at = usize::from(card.came_in());
        card.choices.insert(at, Way::new(LOOKS, does));
        deeds.insert(at, deed);
    }
    // One more of the same is no news. Another one in the place of what was there is.
    let same = old.mark.split_whitespace().all(|it| found.mark.split_whitespace().any(|new| new == it));
    let fresh = |deeds| Behind { deeds, mark: found.mark.clone(), to: found.to.clone(), ..Behind::default() };
    let Some(before) = before else {
        return Ok(Some((card, fresh(deeds), true)));
    };
    let open = before.state == Decided::Open;
    if before.busy || (!open && !matches!(before.state, Decided::Passed { .. }) && same) {
        return Ok(None);
    }
    if !open || !same {
        return Ok(Some((card, fresh(deeds), true)));
    }
    // The same question still stands. Its words may have changed.
    (card.made, card.rev) = (before.made, before.rev);
    card.came.clone_from(&before.came);
    (card.later, card.quiet) = (before.later, before.quiet);
    (card.draft, card.would, card.checked) = (before.draft.clone(), before.would.clone(), before.checked.clone());
    if card.whole.is_empty() {
        card.whole.clone_from(&before.whole);
    }
    // A new display name or choice must never redirect a reply or a press of Settled.
    let service = SERVICES.contains(&name);
    let edited = before.draft.is_empty() && (card.title != before.title || card.whole != before.whole);
    for (n, way) in card.choices.iter_mut().enumerate() {
        let Some(previous) = before.choices.iter().position(|was| was.label == way.label) else { continue };
        way.speaks.clone_from(&before.choices[previous].speaks);
        if service
            && way.label == nova_model::SETTLED
            && let Some(Deed::Out(Out::Set { url: was, .. })) = old.deeds.get(previous)
            && let Some(Deed::Out(Out::Set { url, .. })) = deeds.get_mut(n)
            && was.as_str() != url.as_str()
        {
            if !super::services::refresh_target(Some(was), Some(url), edited) {
                url.clone_from(was);
            } else if edited {
                card.made = w.now.max(before.made.saturating_add(1));
            }
        }
    }
    let to = if !service || super::services::refresh_target(old.to.as_deref(), found.to.as_deref(), edited) {
        found.to.clone()
    } else {
        old.to.clone()
    };
    let changed = card != before || service && (to != old.to || deeds != old.deeds);
    Ok(changed.then_some((card, Behind { deeds, to, ..old }, false)))
}

/// Cards that stand open though the source no longer has them.
fn over(w: &Write, name: &str, seen: &Seen) -> Result<Vec<Decision>> {
    let there = seen.all.iter().map(|found| &found.key).chain(&seen.unsure);
    let there: HashSet<DecisionId> = there.map(|key| id_of(name, key)).collect();
    let mut all = if seen.whole { w.open_decisions()? } else { vec![] };
    all.retain(|card| card.source == name && !card.busy && !there.contains(&card.id));
    // It could look, so it is signed in.
    all.extend(w.decision(out_card(name))?.filter(|card| !matches!(card.state, Decided::Passed { .. })));
    Ok(all)
}

fn differs(w: &Write, name: &str, seen: &Seen) -> Result<bool> {
    for found in &seen.all {
        if next(w, name, found)?.is_some() {
            return Ok(true);
        }
    }
    Ok(!over(w, name, seen)?.is_empty())
}

fn sync(w: &mut Write, name: &str, seen: Seen) -> Result<()> {
    for mut card in over(w, name, &seen)? {
        card.state = Decided::Passed { at: w.now };
        w.put_decision(card)?;
    }
    for found in &seen.all {
        if let Some((card, behind, new)) = next(w, name, found)? {
            let id = card.id;
            w.keep(BEHIND, id.0, Some(&behind))?;
            if new {
                routines::came(w, &found.key, &card)?;
            }
            w.put_decision(card)?;
            if new {
                // What came in at a service costs nothing: no model reads it by itself.
                if !SERVICES.contains(&name) {
                    sort::comes(w, sort::What::Decision(id))?;
                }
                if name == MAIL {
                    letters::comes(w, id)?;
                }
            }
        }
    }
    Ok(())
}

/// Under this name the store keeps in which project something is that the person said once.
const PLACE: &str = "place";

pub fn is_in(w: &mut Write, name: &str, workspace: WorkspaceId) -> Result<()> {
    w.keep(PLACE, id_of(PLACE, name).0, Some(&workspace))
}

/// The workspace that the person named for it, or whose folder is a copy of this repository. Of a name alone, without
/// whose it is, the only one that is called so or is a copy of one that is.
fn place(w: &Write, repo: &str) -> Result<Option<WorkspaceId>> {
    let said = w.kept::<WorkspaceId>(PLACE, id_of(PLACE, repo).0)?.map(|id| w.workspace(id)).transpose()?.flatten();
    if let Some(space) = said.filter(|space| !space.closed) {
        return Ok(Some(space.id));
    }
    let bare = !repo.contains('/');
    let ends = [format!("/{repo}"), format!(":{repo}")];
    let is = |folder: &str| {
        let config = fs::read_to_string(Path::new(folder).join(".git/config")).unwrap_or_default();
        let urls = config.lines().filter_map(|line| line.trim().strip_prefix("url = "));
        urls.map(|url| url.trim_end_matches('/').trim_end_matches(".git"))
            .any(|url| ends.iter().any(|end| url.ends_with(end.as_str())))
    };
    let mut all = w.workspaces()?;
    all.retain(|space| {
        let called = bare && words(&space.name).concat() == words(repo).concat();
        !space.closed && (called || space.folder.as_deref().is_some_and(is))
    });
    Ok(all.first().filter(|_| all.len() == 1).map(|space| space.id))
}

/// Something goes out because of a press. It is in the store before the press counts.
pub fn goes(w: &mut Write, id: DecisionId, source: &str, mut out: Out) -> Result<()> {
    // Send again and an answer from another window compete for the same question.
    if matches!(out, Out::Say { .. }) && SERVICES.contains(&source) {
        let saved = behind(w, id)?;
        if let Some(original) = saved.reply_to {
            let mut question = super::found(w, original)?;
            if question.source != source || !question.replies || question.busy || question.state != Decided::Open {
                return super::refuse(nova_model::NoCode::Late, "This question is no longer waiting for a reply.");
            }
            if super::lets(w, &question)?.is_some() {
                return super::refuse(nova_model::NoCode::Forbidden, "Allow Nova to answer there first.");
            }
            question.busy = true;
            w.put_decision(question)?;
        } else if let Some(last) = saved.retry
            && let Some(Deed::Out(previous)) = behind(w, last)?.deeds.first()
        {
            super::services::recheck(&mut out, previous);
        }
    }
    let it = Going { decision: id, source: source.into(), out, began: None, said: String::new() };
    super::errand(w, Uuid::now_v7(), &Errand::Out(it))
}

/// Brings one of them there, or finds out what became of it.
pub async fn bring(host: &Arc<Host>, id: Uuid, mut it: Going) -> Result<()> {
    let Some(source) = host.source(&it.source) else {
        return host.write(Keep::Disk, |w| arrived(w, id, &it, There::No));
    };
    let ask = async |it: &Going, does: fn(&dyn Source, &Going) -> std::result::Result<There, String>| {
        let (source, it) = (source.clone(), it.clone());
        spawn_blocking(move || does(&*source, &it)).await.unwrap_or_else(|_| Err("It ended in the middle.".into()))
    };
    let reply = matches!(it.out, Out::Say { .. }) && SERVICES.contains(&it.source.as_str());
    let mut uncertain = it.began.is_some();
    if it.began.is_none() {
        let (its, out) = (source.clone(), it.out.clone());
        let before = spawn_blocking(move || its.prepare(out)).await.unwrap_or_else(|_| Err(String::new()));
        let (out, before) = match before {
            Ok(before) => before,
            // It did not even begin.
            Err(why) => {
                it.said = why;
                return host.write(Keep::Disk, |w| arrived(w, id, &it, There::No));
            }
        };
        it.out = out;
        // What is so already needs nobody who does it once more.
        if before > 0 && (reply || matches!(it.out, Out::Set { .. } | Out::Approve { .. })) {
            return host.write(Keep::Disk, |w| arrived(w, id, &it, There::Yes));
        }
        it.began = Some((now(), before));
        // From here on it is never sent again.
        host.write(Keep::Disk, |w| super::errand(w, id, &Errand::Out(it.clone())))?;
        match ask(&it, |source, it| source.submit(&it.out)).await {
            Ok(There::Unknown) => {
                uncertain = true;
                it.said = "The service did not confirm delivery.".into();
            }
            Ok(there) => return host.write(Keep::Disk, |w| arrived(w, id, &it, there)),
            Err(words) => it.said = words,
        }
    } else if let Some((began, _)) = it.began {
        // The program that was started may outlive the host that started it.
        let left = began + source.lasts().as_millis() as i64 - now();
        tokio::time::sleep(Duration::from_millis(left.max(0) as u64)).await;
        it.said = "Nova ended in the middle of it.".into();
    }
    loop {
        let look = |source: &dyn Source, it: &Going| source.happened(&it.out, it.began.map_or(0, |(_, before)| before));
        if let Ok(there) = ask(&it, look).await {
            // An unchanged list may lag a successful post or a write interrupted by a restart.
            let there = if reply && uncertain && there == There::No { There::Unknown } else { there };
            return host.write(Keep::Disk, |w| arrived(w, id, &it, there));
        }
        // Nobody can say yet. The card says that it is on its way, and nothing is sent.
        tokio::time::sleep(source.every().0.min(Duration::from_secs(20))).await;
    }
}

/// Only the latest notice can offer Send again. A direct answer retires the old notice too.
fn notice(w: &mut Write, question: DecisionId, next: Option<DecisionId>) -> Result<()> {
    let mut saved = behind(w, question)?;
    if saved.retry == next {
        return Ok(());
    }
    if let Some(id) = saved.retry
        && let Some(mut card) = w.decision(id)?.filter(|it| it.state == Decided::Open)
    {
        card.state = Decided::Passed { at: w.now };
        w.put_decision(card)?;
    }
    saved.retry = next;
    w.keep(BEHIND, question.0, Some(&saved))
}

/// Now it is known how it ended.
fn arrived(w: &mut Write, id: Uuid, it: &Going, there: There) -> Result<()> {
    done(w, id)?;
    let Some(mut card) = w.decision(it.decision)? else { return Ok(()) };
    let service_reply = matches!(it.out, Out::Say { .. }) && SERVICES.contains(&it.source.as_str());
    if service_reply && let Some(original) = behind(w, it.decision)?.reply_to {
        card.busy = false;
        if there == There::Yes {
            card.came = it.out.says()[0].into();
        }
        w.put_decision(card)?;
        let Some(question) = w.decision(original)? else { return Ok(()) };
        card = question;
    }
    card.busy = false;
    let because = clean(&it.said, 200);
    match (&it.out, there) {
        // Somebody was first, so there is nothing of the person to take back.
        (Out::Set { back: false, .. }, There::Yes) if it.began.is_none() => {
            card.state = Decided::Handled { how: "It was so there already.".into(), at: w.now, undo: false };
        }
        // They took it back while it was on its way.
        (Out::Set { back: false, .. }, There::Yes) if card.state == Decided::Open => {
            card.busy = true;
            goes(w, card.id, &it.source, it.out.back())?;
        }
        (Out::Say { .. }, There::Yes) => {
            card.came = it.out.says()[0].into();
            // What was said to the person and is answered needs nothing more.
            if card.came_in() {
                if service_reply {
                    // A delayed press from another window still names this same card.
                    notice(w, card.id, None)?;
                    card.replies = false;
                }
                card.state = Decided::Handled { how: "You answered it.".into(), at: w.now, undo: false };
            }
        }
        // A card of its own: the one that they were written on can be over by now.
        (Out::Say { url, text }, _) => {
            let lost = DecisionId(Uuid::new_v5(&id, b"lost"));
            if service_reply {
                notice(w, card.id, Some(lost))?;
            }
            let why = format!("{text}\n{because}");
            let title = match there {
                There::Unknown => "Nobody can say whether your words were sent",
                _ => "Your words were not sent",
            };
            let mut again = Decision::new(lost, "trouble", title, why, w.now);
            again.from.clone_from(&card.from);
            again.url = Some(url.clone()).filter(|url| url.starts_with("https://"));
            again.choices = vec![Way::new("Send again", Does::Final), Way::new("Leave it", Does::Back)];
            let behind = Behind {
                deeds: vec![Deed::Out(it.out.clone()), Deed::Nothing],
                via: Some(it.source.clone()),
                reply_to: service_reply.then_some(card.id),
                ..Behind::default()
            };
            put_card(w, again, behind)?;
        }
        (out, There::Yes) => card.came = out.says()[0].into(),
        (out, failed) => {
            // A retry is a new question. A press still coming from another window answered the old one.
            card.made = w.now.max(card.made.saturating_add(1));
            card.state = Decided::Open;
            card.came = match failed {
                There::Some(n, all) => format!("{n} of {all} runs again. {because}"),
                _ if matches!(out, Out::Set { .. }) && !because.is_empty() => because,
                _ => format!("{} {because}", out.says()[1]),
            };
        }
    }
    w.put_decision(card)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use nova_model::Server;
    use nova_store::Store;
    use serde_json::json;

    /// Somebody pressed, and went to lunch before the Allow.
    #[test]
    fn what_was_pressed_goes_for_ten_minutes_and_never_when_it_reads_otherwise() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
        for (minutes, title, goes) in [(9, "Ship it?", true), (10, "Ship it?", false), (1, "Drop it?", false)] {
            let does = |w: &mut Write| {
                let id = ServerId::new();
                let service = json!({"id": id, "rev": 0, "name": format!("s{minutes}"), "reach": {"address": "https://a.example"}, "on": true,
                    "works": "yes", "login": "saved", "presses": true, "made": 1});
                w.put_server(serde_json::from_value::<Server>(service).unwrap())?;
                let card = Decision::new(DecisionId(Uuid::now_v7()), "linear", "Ship it?", "On PAY-12", w.now);
                let out = Out::Say { url: "{}".into(), text: "Yes".into() };
                waits(w, card.clone(), id, out)?;
                let Some(Errand::Held(it)) = w.kept::<Errand>(ERRAND, card.id.0)? else { panic!("it waits") };
                let now = w.decision(card.id)?.unwrap();
                w.put_decision(Decision { title: title.into(), ..now })?;
                w.now += minutes * 60_000;
                held(w, card.id.0, it)?;
                let out = w.all_kept::<Errand>(ERRAND)?.into_iter().filter(|it| matches!(it.1, Errand::Out(_))).count();
                for (id, _) in w.all_kept::<Errand>(ERRAND)? {
                    w.keep::<Errand>(ERRAND, id, None)?;
                }
                Ok((out, w.decision(card.id)?.unwrap()))
            };
            let ((out, card), _) = store.write(Keep::Soon, does).unwrap();
            assert_eq!(
                (out, card.busy, &*card.draft),
                (usize::from(goes), goes, if goes { "" } else { "Yes" }),
                "{minutes} {title}"
            );
            assert_eq!(card.came.is_empty(), goes, "{}", card.came);
        }
    }
}
