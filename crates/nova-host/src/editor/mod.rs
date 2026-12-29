//! A local editor is a caller, never a window. One request, one press in Nova, one answer on this line.
//! The editor cannot send a window act, supply a tool pass, or answer a question.
mod sessions;
mod stdio;

pub(super) use sessions::{answered, cancelled, claim, ended, refused, stop_queued};
pub use stdio::program;

use crate::{
    Host, acts,
    tools::{self, refuse},
    windows,
};
use nova_link::{Ear, Line, Out};
use nova_model::{
    Answer, Ask, AskId, AskKind, AskState, Body, Choice, Down, ItemId, Kind, NoCode, PageAsk, PageWant, Rev, ThingId,
    Wants, place_of,
};
use nova_store::{Error, Keep, Result, Write};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{path::Path, sync::Arc, time::Duration};
use tokio::time::timeout;
use uuid::Uuid;

const ASK: &str = "editor-ask";
const ORIGIN: &str = "A program on this computer asked Nova.";
const CLOSED: &str = "Open a Nova window on this computer first.";
const DENIED: &str = "The person did not allow this request in Nova.";
const MOVED: &str = "What you asked for changed. Check it in Nova first.";
const MAX_TEXT: usize = 128 << 10;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    editor: Call,
    #[serde(skip_serializing_if = "Option::is_none")]
    loaded: Option<Loaded>,
}

// ACP commands return through a loaded session even though they add nothing to it.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Loaded {
    session_id: ThingId,
    cwd: String,
}

impl Loaded {
    fn check(&self, host: &Host, w: &Write) -> Result<()> {
        let it = sessions::session(host, w, self.session_id)?;
        sessions::folder(host, w, &it, Some(&self.cwd))?;
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case", rename_all_fields = "camelCase")]
enum Call {
    Sessions { cwd: Option<String>, cursor: Option<ThingId> },
    NewSession { cwd: String },
    ReadSession { session_id: ThingId, cwd: Option<String> },
    Prompt { session_id: ThingId, text: String, cwd: Option<String> },
    Inbox { words: String },
    Pages {},
    ReadPage { page_id: ThingId },
}

impl Call {
    fn valid(&self, loaded: Option<&Loaded>) -> bool {
        let path = |s: &String| s.len() <= 4096 && !s.contains(char::is_control) && Path::new(s).is_absolute();
        if let Some(session) = loaded
            && (!matches!(self, Self::Inbox { .. } | Self::Pages {} | Self::ReadPage { .. }) || !path(&session.cwd))
        {
            return false;
        }
        match self {
            Self::Sessions { cwd, .. } | Self::ReadSession { cwd, .. } => cwd.as_ref().is_none_or(path),
            Self::NewSession { cwd } => path(cwd),
            Self::Prompt { text, cwd, .. } => {
                cwd.as_ref().is_none_or(path)
                    && !text.trim().is_empty()
                    && text.len() <= 16 << 10
                    && !text.contains('\0')
            }
            Self::Inbox { words } => {
                !words.trim().is_empty() && words.len() <= 512 && !words.contains(char::is_control)
            }
            Self::Pages {} | Self::ReadPage { .. } => true,
        }
    }

    fn question(&self, host: &Host, w: &Write) -> Result<(String, Option<Rev>)> {
        let mut rev = None;
        let what = match self {
            Self::Sessions { cwd, .. } => {
                let project = cwd.as_ref().map(|p| format!(" in {p}")).unwrap_or_default();
                format!("list your sessions and their folders{project}?")
            }
            Self::NewSession { cwd } => format!("start a session in {cwd}?"),
            Self::Prompt { session_id, cwd, .. } | Self::ReadSession { session_id, cwd } => {
                let session = sessions::session(host, w, *session_id)?;
                let folder = sessions::folder(host, w, &session, cwd.as_deref())?;
                rev = Some(session.rev);
                let name = format!(
                    "{} ({}) in {}",
                    tools::plain(&session.name),
                    nova_model::tools::short(session_id.0),
                    tools::plain(&folder.to_string_lossy())
                );
                if let Self::Prompt { text, .. } = self {
                    format!("ask {name} and read the answer?\n\n{text}")
                } else {
                    format!("read recent messages in {name}?")
                }
            }
            Self::Inbox { words } => format!("search your Inbox for \"{words}\"?"),
            Self::Pages {} => "list your open web pages?".into(),
            Self::ReadPage { page_id } => {
                let (address, at) = page(w, *page_id)?;
                rev = Some(at);
                format!("read the visible text on {}?", display(&address))
            }
        };
        Ok((format!("Let an editor {what}"), rev))
    }
}

// The live grant goes away. Its stored origin also identifies old, already closed questions.
pub(super) fn consent(ask: &Ask) -> bool {
    ask.wants == Wants::Leave && ask.why == ORIGIN
}

/// Each ID belongs to exactly one live request. An answer is consumed here, never as a message to the agent.
pub(super) fn ours(w: &Write, id: AskId) -> Result<bool> {
    Ok(w.kept::<bool>(ASK, id.0)? == Some(true))
}

fn close(w: &mut Write, id: Uuid) -> Result<()> {
    w.keep::<bool>(ASK, id, None)?;
    if let Some(mut item) = w.item(ItemId(id))?
        && let Body::Ask(ask) = &mut item.body
        && ask.state == AskState::Open
    {
        let thing = item.thing;
        ask.state = AskState::Over;
        w.put_item(item)?;
        windows::goes_on(w, thing)?;
    }
    Ok(())
}

pub(super) fn stop_questions(w: &mut Write) -> Result<()> {
    for (id, _) in w.all_kept::<bool>(ASK)? {
        close(w, id)?;
    }
    Ok(())
}

/// No editor line survives a host restart.
pub(super) fn pick_up(host: &Host, w: &mut Write) -> Result<()> {
    stop_questions(w)?;
    sessions::pick_up(host, w)
}

// A failed write must not leave an open question or a delivery blocking this session until restart.
fn cleanup(host: &Arc<Host>, write: impl Fn(&Arc<Host>) -> Result<()> + Send + 'static) {
    if write(host).is_ok() {
        return;
    }
    let weak = Arc::downgrade(host);
    host.spawn(async move {
        let mut delay = Duration::from_millis(50);
        loop {
            tokio::time::sleep(delay).await;
            let Some(host) = weak.upgrade() else { return };
            if write(&host).is_ok() {
                return;
            }
            delay = (delay * 2).min(Duration::from_secs(2));
        }
    });
}

struct Pending<'a>(&'a Arc<Host>, AskId);

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        let id = self.1.0;
        cleanup(self.0, move |host| host.write(Keep::Disk, |w| close(w, id)));
    }
}

// Check the window under the same lock that starts the work, also after a slow answer.
fn here<T>(host: &Arc<Host>, f: impl FnOnce(&mut Write) -> Result<(T, acts::Then)>) -> Result<T> {
    let mut core = host.core();
    if !core.has_window() || core.leaves {
        return refuse(NoCode::Forbidden, CLOSED);
    }
    let ((value, order), news) = core.store.write(Keep::Disk, f)?;
    if let Some((thing, order)) = order {
        host.order(&mut core, thing, order);
    }
    host.after(&mut core, news);
    Ok(value)
}

async fn permission(host: &Arc<Host>, call: &Call, loaded: Option<&Loaded>) -> Result<Option<Rev>> {
    let id = AskId::new();
    let rev = here(host, |w| {
        if w.all_kept::<bool>(ASK)?.len() >= 3 {
            return refuse(NoCode::Late, "Answer the open editor questions in Nova first.");
        }
        if let Some(session) = loaded {
            session.check(host, w)?;
        }
        let (text, rev) = call.question(host, w)?;
        let options = ["Allow once", "No"].map(|label| Choice { label: label.into(), note: String::new() }).into();
        let ask = Ask {
            id,
            kind: AskKind::Choice { options, many: false, free: false },
            text,
            why: ORIGIN.into(),
            needs: None,
            window: None,
            helper: None,
            would: None,
            wants: Wants::Leave,
            state: AskState::Open,
        };
        w.keep(ASK, id.0, Some(&true))?;
        w.add(host.nova, ItemId(id.0), None, Body::Ask(ask))?;
        tools::shows(w, host.nova)?;
        Ok((rev, None))
    })?;
    let _pending = Pending(host, id);
    let answer = host.once(|| {
        if !host.core().has_window() {
            return Some(false);
        }
        let item = host.write(Keep::Soon, |w| w.item(ItemId(id.0)));
        match item {
            Ok(Some(item)) if item.thing == host.nova => match item.body {
                Body::Ask(Ask { state: AskState::Open, .. }) => None,
                Body::Ask(Ask { state: AskState::Answered(Answer::Picked(pick)), .. }) => Some(pick == [0]),
                _ => Some(false),
            },
            _ => Some(false),
        }
    });
    if timeout(host.limits.hold, answer).await.unwrap_or(false) { Ok(rev) } else { refuse(NoCode::Forbidden, DENIED) }
}

pub(super) async fn serve(host: &Arc<Host>, request: Request, ear: &mut Ear, line: &Line) {
    // A dropped pipe withdraws the question. Never reconnect or replay an operation for a caller.
    let result = tokio::select! {
        biased;
        _ = ear.frame() => return,
        done = execute(host, request) => done,
    };
    let result = result.map_err(|e| match e {
        Error::No(no) => no.words,
        _ => "Nova could not complete this request.".into(),
    });
    line.end(Out::words(&result).ok());
    std::future::pending().await
}

async fn execute(host: &Arc<Host>, request: Request) -> Result<Value> {
    let Request { editor: call, loaded } = request;
    if !call.valid(loaded.as_ref()) {
        return refuse(NoCode::Invalid, "Check the request.");
    }
    let rev = permission(host, &call, loaded.as_ref()).await?;
    if let Some(session) = &loaded {
        host.write(Keep::Soon, |w| session.check(host, w))?;
    }
    let value = match call {
        Call::Sessions { cwd, cursor } => sessions::list(host, cwd, cursor).await?,
        Call::NewSession { cwd } => sessions::create(host, cwd).await?,
        Call::ReadSession { session_id, cwd } => sessions::read(host, session_id, cwd, rev).await?,
        Call::Prompt { session_id, text, cwd } => {
            sessions::prompt(host, session_id, &text, cwd.as_deref(), rev).await?
        }
        Call::Inbox { words } => {
            let host = host.clone();
            let query = tokio::task::spawn_blocking(move || host.editor_search(&words)).await;
            let text = query.unwrap_or_else(|_| refuse(NoCode::Failed, "The Inbox gave no answer."))?;
            json!({"text":text})
        }
        Call::Pages {} => pages(host)?,
        Call::ReadPage { page_id } => read_page(host, page_id, rev).await?,
    };
    if !host.core().has_window() {
        return refuse(NoCode::Forbidden, CLOSED);
    }
    if let Some(session) = &loaded {
        host.write(Keep::Soon, |w| session.check(host, w))?;
    }
    Ok(value)
}

// Only pages of the person use the window's named-page check. Never take over another agent's browser.
fn address(thing: &nova_model::Thing) -> Option<&str> {
    let Kind::Page { url, profile: nova_model::Profile::Mine } = &thing.kind else { return None };
    let parsed = reqwest::Url::parse(url).ok()?;
    (!thing.settled
        && matches!(parsed.scheme(), "http" | "https")
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && !url.contains(char::is_control))
    .then_some(url)
}

fn display(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or_default()
}

fn page(w: &Write, id: ThingId) -> Result<(String, Rev)> {
    if let Some(it) = w.thing(id)?
        && let Some(url) = address(&it)
    {
        return Ok((url.into(), it.rev));
    }
    refuse(NoCode::Missing, "Choose a web page open in Nova.")
}

fn pages(host: &Arc<Host>) -> Result<Value> {
    let mut core = host.core();
    let mut open =
        core.windows.values().filter(|w| w.is_here()).flat_map(|w| w.pages.iter().copied()).collect::<Vec<_>>();
    open.sort_unstable();
    open.dedup();
    let (pages, _) = core.store.write(Keep::Soon, |w| {
        let mut all = vec![];
        for id in open {
            if let Some(it) = w.thing(id)?
                && let Some(url) = address(&it)
            {
                all.push(json!({"pageId":id,"url":display(url)}));
            }
        }
        Ok(all)
    })?;
    Ok(json!({"pages":pages}))
}

struct Reading<'a>(&'a Host, Uuid, Line);

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        if self.0.hands.withdraw(self.1) {
            crate::say(&self.2, &Down::PageCut { id: self.1 });
        }
    }
}

async fn read_page(host: &Arc<Host>, id: ThingId, rev: Option<Rev>) -> Result<Value> {
    let limit = host.limits.page;
    let call = Uuid::now_v7();
    let (window, url, answer, _reading) = {
        let mut core = host.core();
        let ((url, at), _) = core.store.write(Keep::Soon, |w| page(w, id))?;
        let present = |it: &&crate::Window| it.is_here() && it.pages.contains(&id);
        let Some((&window, seat)) =
            core.windows.iter().filter(|(_, it)| present(it)).max_by_key(|(n, _)| **n).filter(|_| Some(at) == rev)
        else {
            return refuse(NoCode::Missing, MOVED);
        };
        let ask = PageAsk {
            id: call,
            page: id,
            by: host.nova,
            limit: limit.as_millis() as u32,
            want: PageWant::Look,
            given: vec![place_of(&url)],
            person: false,
        };
        let answer = host.hands.wait(call, window, Some(id));
        crate::say(&seat.line, &Down::Page(ask));
        (window, url, answer, Reading(host, call, seat.line.clone()))
    };
    let Ok(Ok(answer)) = timeout(limit, answer).await else { return refuse(NoCode::Missing, MOVED) };
    let mut core = host.core();
    if !answer.ok
        || answer.signed.is_some()
        || !core.windows.get(&window).is_some_and(|it| it.is_here() && it.pages.contains(&id))
        || Some(core.store.write(Keep::Soon, |w| page(w, id))?.0.1) != rev
    {
        return refuse(NoCode::Forbidden, MOVED);
    }
    // Look starts with the browser's own title and full address. Went can arrive later, even on the same site.
    let Some((header, body)) = answer.text.split_once('\n') else { return refuse(NoCode::Forbidden, MOVED) };
    if !header.starts_with('"') || header.rsplit_once("\" ").is_none_or(|(_, at)| at != url) {
        return refuse(NoCode::Forbidden, MOVED);
    }
    if body.len() > MAX_TEXT {
        return refuse(NoCode::Failed, "The page is too long for the editor. Read it in Nova.");
    }
    Ok(json!({"text":tools::data("a page in Nova", body)}))
}
