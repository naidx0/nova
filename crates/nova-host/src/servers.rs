//! What agents can use beside their own tools and ours: servers that the person added.
//!
//! The engine tries them and keeps their keys. A small list goes straight to an agent through a relay.
//! An agent can also find a tool when it needs one, even if the service was connected during the turn.
//!
//! **A key lies in the credential store of the system and nowhere else.** Before it goes there its name is noted, so that
//! an engine that dies in the middle leaves none behind.

pub(crate) mod across;
pub(crate) mod carries;
mod once;
mod paste;
pub(crate) mod plugin;
mod search;
mod sign_in;
#[cfg(any(windows, test))]
mod windows_keys;

use crate::{
    Host,
    acts::Then,
    counts,
    decisions::{self, Which, clean, offers_mail},
    door, foreign, health, loops, rooms, tools, turn,
};
pub(crate) use nova_keys::NO_ROOM as NO_STORE;
use nova_mcp::{
    client::{self, Client, Fault, Renew},
    mailbox::is_not_taken,
};
use nova_model::{
    Got, MAIL, Ms, No, NoCode, Row, Server, ServerId, ThingId, WorkspaceId,
    servers::{
        AskServer, DoServer, Login, MAIL_ADDRESS, May, NO_KEY, NO_PASSWORD, Patience, Reach, Ready, Tool, WANTS_KEY,
        Works,
    },
};
use nova_store::{Error, Keep, Result, Write, no};
pub(crate) use plugin::PLUGINS;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    sync::Notify,
    task::{JoinSet, spawn_blocking},
    time::sleep,
};
use uuid::Uuid;

/// Under these names the store keeps a server's tools, whole, and the keys that nobody needs any more.
const TOOLS: &str = "server-tools";
const LEFT: &str = "server-left";
/// Whether one kept something for a session when it spoke last. Nobody waits then for one of another session.
const ALONE: &str = "server-alone";
/// The number of the person's own app at Slack.
const APP: &str = "server-app";
/// When the person signed in to it last, or gave it a key. An older Nova did not write that down.
const SINCE: &str = "server-since";
/// Relays that find it changed do not make the engine look all the time.
const AGAIN: Duration = Duration::from_secs(60);
/// What was not reached is tried again after one round of the mail, then after two more, and at last always after so many.
const ROUNDS: u32 = 5;
const BROKE: &str = "Couldn't test it. See the log for details.";
/// Letters of what a tool says about itself, in the list.
const ABOUT: usize = 200;
const GONE: &str = "This no longer exists.";

#[derive(Default)]
pub(crate) struct Session {
    local: tokio::sync::Mutex<Option<Arc<once::Line>>>,
    remote: tokio::sync::Mutex<Option<across::Pipe>>,
}

/// Where secrets lie. An error is one sentence for the person and holds nothing of them.
pub trait Keys: Send + Sync {
    fn get(&self, of: &str) -> std::result::Result<Option<String>, String>;
    fn put(&self, of: &str, value: &str) -> std::result::Result<(), String>;
    /// Also right when it is not there.
    fn remove(&self, of: &str) -> std::result::Result<(), String>;
    /// The person pressed for one that `get` calls `OLDER`, so the system may ask them for it.
    fn asks(&self, _: &str) -> std::result::Result<(), String> {
        Ok(())
    }
}

/// The store of this system.
pub struct SystemKeys(nova_keys::SystemKeys);

impl SystemKeys {
    pub fn new(folder: &Path) -> Self {
        Self(nova_keys::SystemKeys::new("nova.servers.v1", folder))
    }
}

/// Everything of this work that lies in the store of the system, for a person who wants it gone. `sites`: the name of the
/// passwords for pages, which all work on this computer shares. On a Mac they lie in the folder and go with it.
#[cfg(windows)]
pub fn forget(folder: &Path, sites: &str) -> std::result::Result<(), String> {
    let away = |keys: &nova_keys::SystemKeys, begin: &str| {
        keys.names(begin)?.iter().try_for_each(|name| nova_keys::Keys::remove(keys, name))
    };
    let file = folder.join("nova.db");
    // One that cannot be read names nobody, and must not keep the work here for ever.
    if file.is_file()
        && let Ok(mut store) = nova_store::Store::open(&file)
        && let Ok((all, _)) = store.write(Keep::Soon, |w| Ok((w.servers()?, w.all_kept::<Vec<String>>(LEFT)?)))
    {
        let keys = nova_keys::SystemKeys::new("nova.servers.v1", folder);
        let ids = all.0.into_iter().map(|it| it.id.0).chain(all.1.into_iter().map(|it| it.0));
        ids.into_iter().try_for_each(|id| away(&keys, &format!("{id}/")))?;
    }
    let slot = std::fs::read_to_string(folder.join("road/profile")).ok();
    if let Some(slot) = slot.and_then(|it| uuid::Uuid::parse_str(it.trim()).ok()) {
        away(&nova_keys::SystemKeys::new("nova.road.v1", folder), &slot.to_string())?;
    }
    let sites = nova_keys::SystemKeys::new(sites, folder);
    // What opens them last: without it nobody opens what is still there.
    ["https://", "http://", "lock", "vault"].into_iter().try_for_each(|begin| away(&sites, begin))
}

#[cfg(not(windows))]
pub fn forget(_: &Path, _: &str) -> std::result::Result<(), String> {
    Ok(())
}

/// A sign-in, which is too long for one entry of Windows.
#[cfg(windows)]
fn long(of: &str) -> bool {
    of.rsplit_once('/').is_some_and(|(_, part)| part == sign_in::LOGIN)
}

impl Keys for SystemKeys {
    fn get(&self, of: &str) -> std::result::Result<Option<String>, String> {
        #[cfg(windows)]
        if long(of) {
            return windows_keys::get(&self.0, of);
        }
        self.0.words(of)
    }

    fn put(&self, of: &str, value: &str) -> std::result::Result<(), String> {
        #[cfg(windows)]
        if long(of) {
            return windows_keys::put(&self.0, of, value);
        }
        self.0.put_words(of, value)
    }

    fn remove(&self, of: &str) -> std::result::Result<(), String> {
        #[cfg(windows)]
        if long(of) {
            return windows_keys::remove(&self.0, of);
        }
        nova_keys::Keys::remove(&self.0, of)
    }

    #[cfg(target_os = "macos")]
    fn asks(&self, of: &str) -> std::result::Result<(), String> {
        self.0.asks(of)
    }
}

pub struct Servers {
    grants: Mutex<HashMap<ServerId, std::sync::Weak<tokio::sync::Mutex<()>>>>,
    keys: Option<Arc<dyn Keys>>,
    patience: Patience,
    /// One is to be tried, or left keys behind.
    wake: Notify,
    looked: Mutex<HashMap<ServerId, Instant>>,
    away: Mutex<HashMap<String, tokio::time::Instant>>,
    /// Their keys go into the store right now.
    adding: Mutex<HashSet<ServerId>>,
    /// Serializes adding servers so a replayed paste cannot create duplicates before the first commits.
    adds: tokio::sync::Mutex<()>,
    lines: once::Lines,
    /// Whether one keeps something for a session, of those that spoke since this engine runs.
    alone: Mutex<HashMap<ServerId, bool>>,
    /// Whether each knows only an older version, so nobody asks it for the newest first.
    old: Mutex<HashMap<ServerId, bool>>,
}

impl Servers {
    pub fn new(keys: Option<Arc<dyn Keys>>, patience: Patience) -> Self {
        Self {
            keys,
            patience,
            wake: Notify::new(),
            looked: Mutex::default(),
            away: Mutex::default(),
            adding: Mutex::default(),
            adds: tokio::sync::Mutex::new(()),
            grants: Mutex::default(),
            lines: once::Lines::default(),
            alone: Mutex::default(),
            old: Mutex::default(),
        }
    }

    fn adding(&self) -> std::sync::MutexGuard<'_, HashSet<ServerId>> {
        crate::lock(&self.adding)
    }

    /// Something about a server has changed.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    async fn keys<T: Send + 'static>(
        &self,
        does: impl FnOnce(&dyn Keys) -> std::result::Result<T, String> + Send + 'static,
    ) -> std::result::Result<T, String> {
        let keys = self.keys.clone().ok_or(NO_STORE)?;
        spawn_blocking(move || does(&*keys)).await.unwrap_or_else(|_| Err(NO_STORE.into()))
    }
}

/// A tool for the list.
fn shown(tool: &Value) -> Tool {
    let words = |name: &str| tool[name].as_str().unwrap_or_default();
    let about = words("description").lines().find(|line| !line.trim().is_empty());
    let clean = |text| clean(text, ABOUT);
    Tool { name: clean(words("name")), about: clean(about.unwrap_or_default()), reads: client::allowed(tool, true) }
}

fn account(id: ServerId, name: &str) -> String {
    format!("{id}/{name}")
}

pub fn perform(w: &mut Write, act: &DoServer) -> Result<Then> {
    let id = act.id();
    let Some(mut it) = w.server(id)? else { return Err(Error::No(no(NoCode::Missing, GONE))) };
    match act {
        DoServer::Switch { on, .. } => {
            if !on && it.login == Some(Login::Waiting) {
                sign_in::needed(w, &mut it, &Fault::SignIn.words())?;
            }
            (it.trying, it.loading) = (None, false);
            // Who switches it on wants to know whether it works.
            if *on && !it.on {
                it.is_tried_anew();
            }
            it.on = *on;
        }
        DoServer::SwitchIn { workspace, on, .. } => {
            it.not_in.retain(|not| not != workspace);
            if !on {
                it.not_in.push(*workspace);
            }
        }
        DoServer::Mail { on, .. } => it.mail = it.mail.map(|_| *on),
        DoServer::Agents { on, .. } => (it.agents, it.inbox) = (*on, *on),
        DoServer::Thinks { on, .. } => {
            if *on && !it.is_post() {
                return Err(Error::No(no(NoCode::Invalid, "This doesn't receive email.")));
            }
            // Those that came before have waited for this word.
            if *on && !it.thinks {
                crate::decisions::may_draft(w, id)?;
            }
            it.thinks = *on;
        }
        DoServer::May { may, .. } => {
            if it.reach.mailbox().is_some() {
                return Err(Error::No(no(NoCode::Invalid, "Emails are only sent when you send them.")));
            }
            (it.presses, it.writes) = (*may > May::Reads, *may == May::Agents);
            // The browser asks only for reading now.
            if *may > May::Reads && it.login == Some(Login::Waiting) && !it.apart {
                sign_in::needed(w, &mut it, "Sign in again to do that.")?;
            }
        }
        DoServer::Try { .. } => {
            if it.login != Some(Login::Waiting) {
                it.is_tried_anew();
            }
        }
        DoServer::SignOut { .. } => {
            if it.login.is_none() {
                return Err(Error::No(no(NoCode::Invalid, "You're not signed in.")));
            }
            sign_in::needed(w, &mut it, &Fault::SignIn.words())?;
            if it.login != Some(Login::Saved) {
                it.login = Some(Login::Needed);
            }
        }
        DoServer::Drop { .. } => {
            w.keep::<Vec<Value>>(TOOLS, id.0, None)?;
            w.keep::<String>(APP, id.0, None)?;
            w.keep::<bool>(ALONE, id.0, None)?;
            w.keep::<Ms>(SINCE, id.0, None)?;
            sign_in::leave(w, id, &it.keys)?;
            if it.login == Some(Login::Saved) {
                sign_in::forget(w, id)?
            }
            crate::decisions::mailbox_goes(w, id)?;
            counts::server_goes(w, id)?;
            w.delete_server(id)?;
            return Ok(None);
        }
    }
    w.put_server(it)?;
    Ok(None)
}

/// The person signed out of it on this computer at that moment, wherever they said so. Who signed in or gave it a key later
/// stays. What an agent has open there ends with its row: see `Passes::changed`.
pub(crate) fn signs_out(w: &mut Write, id: ServerId, at: Ms) -> Result<()> {
    let Some(mut it) = w.server(id)? else { return Ok(()) };
    if w.kept::<Ms>(SINCE, id.0)?.is_some_and(|since| crate::signed::is_later(w, since, at)) {
        return Ok(());
    }
    if it.login == Some(Login::Waiting) && it.apart {
        // The browser asks for a wider right. Without it they have what they had.
        sign_in::needed(w, &mut it, "")?;
    }
    if it.login == Some(Login::Saved) {
        sign_in::needed(w, &mut it, &Fault::SignIn.words())?;
        it.login = Some(Login::Needed);
    } else if it.login.is_none() && !it.keys.is_empty() {
        decisions::nothing_goes(w, id)?;
        sign_in::leave(w, id, &it.keys)?;
        (it.works, it.trying, it.loading) = (Works::No(without(&it, &it.keys[0])), None, false);
    } else {
        return Ok(());
    }
    w.put_server(it)
}

/// What one reads when this key of it is not in the store.
fn without(it: &Server, key: &str) -> String {
    if it.reach.mailbox().is_some() { NO_PASSWORD.into() } else { format!("{key} {NO_KEY}") }
}

/// Whether the agent of this thread may use it. Not where others are in the room: it reaches what is the owner's, and
/// words of a guest come in many ways. For the same reason not where another program stands behind it. And not the
/// person's own letters and talks while they say no.
fn may(w: &Write, thing: ThingId, it: &Server) -> Result<bool> {
    Ok(w.thing(thing)?.is_some_and(|t| enabled(it, t.workspace))
        && rooms::table(w, thing)?.is_none()
        && door::behind(w, thing)?.is_none())
}

pub(crate) fn enabled(it: &Server, space: WorkspaceId) -> bool {
    it.serves(space)
}

fn put_in(text: &str, keys: &[(String, String)]) -> String {
    keys.iter().fold(text.into(), |text, (name, value)| text.replace(&format!("${{{name}}}"), value))
}

/// What a pasted text would connect, before anything is added.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Looked {
    pub name: String,
    /// The program that would run on this computer. A key in it is only named.
    pub runs: Option<String>,
}

pub fn look_at(text: &str) -> std::result::Result<Vec<Looked>, String> {
    let of = |one: paste::Pasted| {
        let runs = match one.reach {
            Reach::Program { command, args } => Some([vec![command], args].concat().join(" ")),
            Reach::Address(_) => None,
        };
        Looked { name: one.name, runs }
    };
    Ok(paste::read(text)?.into_iter().map(of).collect())
}

type Came<T> = std::result::Result<T, No>;

fn failed(words: impl Into<String>) -> No {
    no(NoCode::Failed, words)
}

impl Host {
    pub async fn asked_of_servers(self: &Arc<Self>, ask: AskServer) -> Came<Got> {
        match ask {
            AskServer::Install { folder, id, selected } => self.install(folder, id, selected).await,
            AskServer::RemovePlugin { id } => self.remove_plugin(id).await,
            AskServer::Plugins => self.plugins(),
            AskServer::Uses => {
                self.writes_uses();
                self.write(Keep::Soon, |w| counts::servers(w)).map(Got::ServerUses).map_err(crate::failed)
            }
            AskServer::Preview { folder } => self.preview(folder).await.map(|p| Got::Plugins(vec![p])),
            AskServer::List { proof } => self.direct_tools(&proof).await.map(Got::DirectTools).map_err(crate::failed),
            AskServer::SignIn { server } => self.sign_in(server).await.map(Got::Visit),
            AskServer::Add { text, mail } => self.add_servers(&text, mail).await.map(Got::Added),
        }
    }

    /// The person wants it to work again. What an older Nova left in the keychain comes over now, and the system asks them.
    pub(crate) async fn opens_older(self: &Arc<Self>, id: ServerId) {
        let names = self.write(Keep::Soon, |w| Ok(w.server(id)?.filter(|it| it.on).map(|it| it.keys)));
        let Ok(Some(names)) = names else { return };
        let asks = move |keys: &dyn Keys| {
            let older = |of: &String| keys.get(of).is_err_and(|why| why == nova_keys::OLDER);
            names.iter().map(|name| account(id, name)).filter(older).try_for_each(|of: String| keys.asks(&of))
        };
        // What came of it is said by the try behind this.
        _ = self.servers.keys(asks).await;
    }

    /// Something was not as it should be there. It is tried again, but not all the time.
    pub fn look_at_server(self: &Arc<Self>, id: ServerId) {
        let mut looked = crate::lock(&self.servers.looked);
        if looked.get(&id).is_none_or(|at| at.elapsed() > AGAIN) {
            looked.insert(id, Instant::now());
            drop(looked);
            // Nobody pressed, so what went wrong stands until something answers.
            _ = self.write(Keep::Soon, |w| {
                // One that is tried now says it by itself, and a password that was refused is said again only by a press.
                let known = |it: &Server| match &it.works {
                    Works::Trying => true,
                    Works::No(why) => is_not_taken(why),
                    Works::Yes => false,
                };
                let there = w.server(id)?.filter(|it| it.login != Some(Login::Waiting) && !known(it));
                let Some(mut it) = there else { return Ok(()) };
                (it.works, it.trying, it.loading) = (Works::Trying, None, false);
                w.put_server(it)
            });
        }
    }

    fn run_of(&self, proof: &str) -> Came<ThingId> {
        self.passes.thing(proof).ok_or_else(|| no(NoCode::Forbidden, "This run has ended."))
    }

    async fn ready_for(self: &Arc<Self>, proof: &str, server: ServerId, refused: Option<Uuid>) -> Came<Ready> {
        let thing = self.run_of(proof)?;
        let off = "It is switched off for this session.";
        let (it, reads, folder) = self
            .write(Keep::Soon, |w| {
                let it = w.server(server)?.ok_or(Error::No(no(NoCode::Missing, GONE)))?;
                if !may(w, thing, &it)? {
                    return Err(Error::No(no(NoCode::Forbidden, off)));
                }
                let space = w.thing(thing)?.ok_or(Error::No(no(NoCode::Missing, GONE)))?.workspace;
                Ok((it, health::reads(w, thing)?, tools::folder_of(self, w, space)?))
            })
            .map_err(crate::failed)?;
        let ready = self.ready(&it, folder, reads || it.only_reads(), refused).await.map_err(failed)?;
        self.run_of(proof)?;
        let allowed = self
            .write(Keep::Soon, |w| {
                let Some(now) = w.server(server)? else { return Ok(false) };
                Ok(now.reach == it.reach
                    && now.login == it.login
                    && now.keys == it.keys
                    && may(w, thing, &now)?
                    && (ready.reads || !(now.only_reads() || health::reads(w, thing)?)))
            })
            .map_err(crate::failed)?;
        if !allowed {
            return Err(no(NoCode::Forbidden, off));
        }
        Ok(ready)
    }

    /// With its keys put in.
    async fn ready(
        self: &Arc<Self>,
        it: &Server,
        folder: PathBuf,
        reads: bool,
        refused: Option<Uuid>,
    ) -> std::result::Result<Ready, String> {
        let (id, names) = (it.id, it.keys.clone());
        let access = match it.login {
            Some(Login::Saved) => Some(self.access(id, refused).await?),
            _ if refused.is_some() => return Err(Fault::SignIn.words()),
            _ => None,
        };
        let keys = if names.is_empty() {
            vec![]
        } else {
            let of = it.clone();
            self.servers
                .keys(move |keys| {
                    let one = |name: String| {
                        let value = keys.get(&account(id, &name))?.ok_or_else(|| without(&of, &name))?;
                        Ok((name, value))
                    };
                    names.into_iter().map(one).collect::<std::result::Result<Vec<_>, String>>()
                })
                .await?
        };
        let folder = folder.display().to_string();
        let fill = |text: &String| put_in(text, &keys).replace(paste::FOLDER, &folder);
        let (reach, with) = match &self.starts_as(it) {
            // This program itself, wherever it lies now.
            Reach::Program { args, .. } if let Some((address, own)) = it.reach.starts_mailbox() => {
                let (me, words) = self.tools.as_ref().ok_or("Part of Nova is missing. Reinstall Nova.")?;
                args[3..].iter().try_for_each(|at| client::reaches(at.rsplit_once(':').map_or(at, |it| it.0)))?;
                let front = words[..words.len().saturating_sub(1)].iter();
                let args = front.chain(&own).cloned().collect();
                let with = keys.iter().cloned().chain([(MAIL_ADDRESS.into(), address.into())]).collect();
                (Reach::Program { command: me.display().to_string(), args }, with)
            }
            Reach::Program { command, args } => {
                (Reach::Program { command: fill(command), args: args.iter().map(fill).collect() }, keys.clone())
            }
            Reach::Address(url) => {
                let head = keys.iter().filter(|(name, _)| !url.contains(&format!("${{{name}}}")));
                (Reach::Address(fill(url)), head.cloned().collect())
            }
        };
        let tools = self.write(Keep::Soon, |w| w.kept(TOOLS, id.0)).ok().flatten().unwrap_or_default();
        let secrets =
            keys.into_iter().filter(|(name, value)| paste::private(name, value)).map(|(_, value)| value).collect();
        Ok(Ready {
            name: it.name.clone(),
            reach,
            with,
            access,
            secrets,
            folder,
            tools,
            reads,
            patience: self.servers.patience,
        })
    }

    async fn add_servers(self: &Arc<Self>, text: &str, mail: bool) -> Came<Vec<ServerId>> {
        let _one = self.servers.adds.lock().await;
        let all = paste::read(text).map_err(|words| no(NoCode::Invalid, words))?;
        let had = self.write(Keep::Soon, |w| w.servers()).map_err(crate::failed)?;
        let owned = self.plugin_servers()?;
        let (mut names, mut made, mut values) =
            (had.iter().map(|it| it.name.clone()).collect::<HashSet<_>>(), vec![], vec![]);
        names.insert(nova_mcp::NOVA.into());
        for one in all {
            // The same one again brings a new key, say.
            let same = had
                .iter()
                .find(|it| !owned.contains(&it.id) && it.reach == one.reach && (one.guessed || it.name == one.name));
            let more = (2..).map(|n| format!("{}-{n}", one.name));
            let mut free = [one.name.clone()].into_iter().chain(more).filter(|name| !names.contains(name));
            let name = same.map_or_else(|| free.next().unwrap_or_default(), |it| it.name.clone());
            names.insert(name.clone());
            let id = same.map_or_else(ServerId::new, |it| it.id);
            let now = nova_store::now();
            // Slack is connected so that agents know what was said there. A mailbox waits for a word of its own.
            let slack = one.reach.is_slack();
            let server = Server {
                id,
                rev: 0,
                name,
                reach: one.reach,
                keys: one.keys.iter().map(|(name, _)| name.clone()).collect(),
                login: None,
                on: one.on,
                not_in: same.map(|it| it.not_in.clone()).unwrap_or_default(),
                works: Works::Trying,
                tools: same.map(|it| it.tools.clone()).unwrap_or_default(),
                mail: same.and_then(|it| it.mail).filter(|_| !mail).or(mail.then_some(true)),
                agents: same.map_or(slack, |it| it.agents),
                inbox: same.map_or(slack, |it| it.inbox),
                thinks: same.is_some_and(|it| it.thinks),
                writes: same.is_some_and(|it| it.writes),
                presses: same.is_some_and(|it| it.presses),
                apart: same.is_some_and(|it| it.apart),
                brings: same
                    .map(|it| it.brings.clone())
                    .filter(|all| all.iter().all(|it| it.went.reads()))
                    .unwrap_or_default(),
                trying: one.on.then(|| (now, now + self.servers.patience.start as nova_model::Ms)),
                loading: false,
                made: same.map_or(now, |it| it.made),
            };
            values.extend(one.keys.into_iter().map(|(name, value)| (account(id, &name), value)));
            made.push((server, same.map(|it| it.keys.clone()).unwrap_or_default(), one.app));
        }
        let ids: Vec<ServerId> = made.iter().map(|(it, ..)| it.id).collect();
        if !values.is_empty() {
            // Until the server is there its keys are left over, whatever happens in between.
            let note = |w: &mut Write| {
                for (it, ..) in made.iter().filter(|(it, ..)| !had.iter().any(|had| had.id == it.id)) {
                    w.keep(LEFT, it.id.0, Some(&it.keys))?;
                }
                Ok(())
            };
            self.servers.adding().extend(&ids);
            let noted = self.write(Keep::Disk, note);
            let put = move |keys: &dyn Keys| values.iter().try_for_each(|(of, value)| keys.put(of, value));
            let put = match noted {
                Ok(()) => self.servers.keys(put).await,
                Err(e) => Err(crate::failed(e).words),
            };
            if let Err(words) = put {
                self.servers.adding().retain(|id| !ids.contains(id));
                self.servers.wake();
                return Err(failed(format!("{words} Nothing was added.")));
            }
        }
        let added = self.write(Keep::Disk, |w| {
            for (mut it, before, app) in made {
                let mut left: Vec<String> = w.kept(LEFT, it.id.0)?.unwrap_or_default();
                left.extend(before);
                left.retain(|name| !it.keys.contains(name));
                left.sort_unstable();
                left.dedup();
                w.keep(LEFT, it.id.0, Some(&left).filter(|left| !left.is_empty()))?;
                if let Some(had) = w.server(it.id)?
                    && had.login == Some(Login::Saved)
                {
                    if it.keys.is_empty() && had.reach == it.reach && app.is_none() {
                        it.login = had.login;
                    } else {
                        sign_in::forget(w, it.id)?;
                    }
                }
                if app.is_some() {
                    w.keep(APP, it.id.0, app.as_ref())?;
                }
                if !it.keys.is_empty() {
                    let now = w.now;
                    w.keep(SINCE, it.id.0, Some(&now))?;
                }
                w.put_server(it)?;
            }
            Ok(())
        });
        self.servers.adding().retain(|id| !ids.contains(id));
        self.servers.wake();
        added.map(|()| ids).map_err(crate::failed)
    }

    pub async fn open_server(self: &Arc<Self>, it: &Server) -> std::result::Result<Client, Fault> {
        let folder = self.folder.join("work");
        _ = fs::create_dir_all(&folder);
        let ready = self.ready(it, folder, false, None).await?;
        let renew = ready.access.as_ref().map(|_| self.renewal(it.id));
        self.opens_server(it.id, &ready, renew, None).await
    }

    /// One at a time says the password of a mailbox: when it is refused to one, no other says it after that.
    pub(crate) async fn at_mailbox(&self, it: &Server) -> Option<tokio::sync::OwnedMutexGuard<()>> {
        it.reach.mailbox()?;
        Some(self.servers.grant(it.id).lock_owned().await)
    }

    /// The same for who looks by themselves. Nothing when its password was refused since they began, or is tried now.
    pub(crate) async fn at_mailbox_that_works(
        self: &Arc<Self>,
        it: &Server,
    ) -> std::result::Result<Option<tokio::sync::OwnedMutexGuard<()>>, String> {
        let one = self.at_mailbox(it).await;
        let now = self.write(Keep::Soon, |w| w.server(it.id)).map_err(|e| e.to_string())?;
        let works = one.is_none() || now.is_some_and(|it| it.works == Works::Yes);
        works.then_some(one).ok_or_else(String::new)
    }

    /// Starts it, asks what it can do, and ends it. Gives up by itself when its start patience runs out,
    /// unless it runs an installer or keeps printing progress (up to five times `start`).
    async fn try_server(self: Arc<Self>, mut it: Server) {
        use std::sync::atomic::{AtomicU64, Ordering};
        let start = Duration::from_millis(self.servers.patience.start);
        let span = || if start.as_secs() <= 1 { "a second".into() } else { format!("{} seconds", start.as_secs()) };
        let folder = self.folder.join("work");
        _ = fs::create_dir_all(&folder);
        let _one = self.at_mailbox(&it).await;
        let rev = Arc::new(AtomicU64::new(it.rev));
        let came = match tokio::time::timeout(start, self.ready(&it, folder, false, None)).await {
            Ok(Ok(ready)) => {
                let renew = ready.access.as_ref().map(|_| self.renewal(it.id));
                let (host, id, rev_loading) = (self.clone(), it.id, rev.clone());
                let on_loading = Arc::new(move |left: Duration| {
                    let want = rev_loading.load(Ordering::Relaxed);
                    if let Ok(Some(next_rev)) = host.write(Keep::Soon, |w| {
                        let Some(mut now) = w.server(id)?.filter(|now| now.rev == want && now.works == Works::Trying)
                        else {
                            return Ok(None);
                        };
                        let began = now.trying.map_or(w.now, |(b, _)| b);
                        now.loading = true;
                        now.trying = Some((began, w.now + left.as_millis() as nova_model::Ms));
                        w.put_server(now)?;
                        Ok(w.server(id)?.map(|s| s.rev))
                    }) {
                        rev_loading.store(next_rev, Ordering::Relaxed);
                    }
                });
                self.opens_server(it.id, &ready, renew, Some(on_loading)).await
            }
            Ok(Err(why)) => Err(Fault::Says(why)),
            Err(_) => Err(Fault::Says(format!("It didn't respond within {}.", span()))),
        };
        it.rev = rev.load(Ordering::Relaxed);
        _ = self.checked(&it, came.as_ref());
    }

    async fn tries(self: Arc<Self>, it: Server) {
        let id = it.id;
        if loops::whole(self.clone().try_server(it)).await.is_none() {
            self.not_tried(id);
        }
    }

    /// Nova itself broke at it. It is not tried anew all the time, only when somebody asks for that.
    fn not_tried(self: &Arc<Self>, id: ServerId) {
        let Ok(Some(it)) = self.write(Keep::Soon, |w| w.server(id)) else { return };
        if it.works != Works::Yes {
            _ = self.checked(&it, Err(&Fault::Says(BROKE.into())));
        }
    }

    /// Tries at once what was only not reached. Whether one of them is there again.
    pub async fn reaches_again(self: &Arc<Self>) -> bool {
        let all = || self.write(Keep::Soon, |w| w.servers()).unwrap_or_default();
        let cut: Vec<_> = all().into_iter().filter(is_only_cut_off).collect();
        let mut tries = JoinSet::new();
        for it in &cut {
            tries.spawn(self.clone().tries(it.clone()));
        }
        tries.join_all().await;
        !cut.is_empty() && all().iter().any(|it| it.works == Works::Yes && cut.iter().any(|was| was.id == it.id))
    }

    pub(crate) fn checked(self: &Arc<Self>, it: &Server, came: std::result::Result<&Client, &Fault>) -> Result<()> {
        let tried = self.write(Keep::Disk, |w| {
            // Changed meanwhile: it is tried once more, as it is now.
            let Some(mut now) = w.server(it.id)?.filter(|now| now.rev == it.rev) else { return Ok(None) };
            let there = now.works != Works::Yes && came.is_ok();
            let tried = Which::of(&now).map(Which::name).or(now.reach.mailbox().map(|_| MAIL)).filter(|_| there);
            (now.trying, now.loading) = (None, false);
            match came {
                Ok(server) => {
                    if now.login.is_some_and(Login::asks) {
                        now.login = None
                    }
                    now.tools = server.tools.iter().map(shown).collect();
                    // Mail comes to the Inbox when the person says so. What a service is connected for comes there at once.
                    let comes = Which::of(&now).is_some();
                    now.mail = (comes || offers_mail(&server.tools)).then(|| now.mail.unwrap_or(comes));
                    now.works = Works::Yes;
                    w.keep(TOOLS, it.id.0, Some(&server.tools))?;
                }
                Err(Fault::SignIn) => {
                    let ran_out = matches!(now.login, Some(Login::Saved | Login::Expired));
                    let why = if ran_out { sign_in::AGAIN.into() } else { Fault::SignIn.words() };
                    sign_in::needed(w, &mut now, &why)?;
                }
                Err(fault) => {
                    let works = Works::No(clean(&fault.clone().words(), 300));
                    // It was tried by itself, and all is as it was: nobody hears of that.
                    if now.works == works {
                        return Ok(None);
                    }
                    now.works = works;
                }
            }
            w.put_server(now)?;
            Ok(tried)
        })?;
        if let Some(name) = tried {
            self.control.was_tried(name);
        }
        if tried == Some(MAIL) {
            // Its letters come into the Inbox now, too, and from then on it says itself what is new.
            self.inbox.asked.notify_one();
        }
        Ok(())
    }

    async fn drop_keys(self: Arc<Self>, id: ServerId) {
        let _guard = self.servers.grant(id).lock_owned().await;
        if self.servers.adding().contains(&id) {
            return;
        }
        let Ok(Some(names)) = self.write(Keep::Soon, |w| w.kept::<Vec<String>>(LEFT, id.0)) else { return };
        let only = names.clone();
        let gone = move |keys: &dyn Keys| names.iter().try_for_each(|name| keys.remove(&account(id, name)));
        // A store that is locked now is asked again at the next start.
        if self.servers.keys(gone).await.is_ok() {
            _ = self.write(Keep::Disk, |w| {
                let mut left: Vec<String> = w.kept(LEFT, id.0)?.unwrap_or_default();
                left.retain(|name| !only.contains(name));
                w.keep(LEFT, id.0, Some(&left).filter(|left| !left.is_empty()))
            });
        }
    }
}

/// Sign-ins of an engine that died before a server was there. Only at its start: later one may be under way.
pub fn cut(host: &Arc<Host>) {
    _ = host.write(Keep::Disk, |w| {
        for mut it in w.servers()?.into_iter().filter(|it| it.login == Some(Login::Waiting)) {
            sign_in::needed(w, &mut it, "Sign-in wasn't completed. Try again.")?;
            w.put_server(it)?;
        }
        Ok(())
    });
}

/// Whether it can be well again without anybody. It brings something to the Inbox and was not reached. Where a password or
/// a key was not taken, the person has to do something first: who says it again and again is shut out in the end. And a
/// program of somebody else can open a page each time that it starts.
fn is_only_cut_off(it: &Server) -> bool {
    let Works::No(why) = &it.works else { return false };
    let quiet = matches!(it.reach, Reach::Address(_)) || it.reach.mailbox().is_some();
    let signed_in = it.login.is_none_or(|it| it == Login::Saved);
    let asks = [WANTS_KEY, NO_PASSWORD, BROKE].contains(&&**why) || why.ends_with(NO_KEY) || is_not_taken(why);
    it.on && it.mail == Some(true) && quiet && signed_in && !asks
}

/// Tries what is to be tried, each beside the others, and what was only cut off now and then by itself. Takes away keys
/// that nobody needs.
pub async fn keep(host: Arc<Host>) {
    // With each, whether it is tried by itself: who presses does not wait for that.
    let (mut tries, mut at): (JoinSet<_>, HashSet<(ServerId, bool)>) = (JoinSet::new(), HashSet::new());
    let mut attempted = HashSet::new();
    // When it is tried by itself the next time, and after how many rounds then.
    let mut again: HashMap<ServerId, (Ms, u32)> = HashMap::new();
    let round = host.limits.mail.as_millis() as Ms;
    loop {
        let look = |w: &mut Write| Ok((w.servers()?, w.all_kept::<Vec<String>>(LEFT)?));
        if let Ok((all, left)) = host.write(Keep::Soon, look) {
            for it in all.iter().filter(|it| it.works == Works::Trying && it.login != Some(Login::Waiting)) {
                if at.insert((it.id, false)) {
                    let (host, mut it) = (host.clone(), it.clone());
                    let start = host.servers.patience.start as nova_model::Ms;
                    if it.trying.is_none_or(|(_, until)| until <= nova_store::now())
                        && let Ok(Some(stamped)) = host.write(Keep::Soon, |w| {
                            let Some(mut now) =
                                w.server(it.id)?.filter(|now| now.rev == it.rev && now.works == Works::Trying)
                            else {
                                return Ok(None);
                            };
                            now.trying = Some((w.now, w.now + start));
                            w.put_server(now)?;
                            w.server(it.id)
                        })
                    {
                        it = stamped;
                    }
                    tries.spawn(async move {
                        let id = it.id;
                        host.tries(it).await;
                        (id, false)
                    });
                }
            }
            again.retain(|id, _| all.iter().any(|it| it.id == *id && is_only_cut_off(it)));
            for it in all.into_iter().filter(is_only_cut_off) {
                let (next, rounds) = again.entry(it.id).or_insert((nova_store::now() + round, 1));
                if *next <= nova_store::now() && at.insert((it.id, true)) {
                    *rounds = ROUNDS.min(*rounds + 1);
                    *next = nova_store::now() + round * Ms::from(*rounds);
                    let host = host.clone();
                    tries.spawn(async move {
                        let id = it.id;
                        host.tries(it).await;
                        (id, true)
                    });
                }
            }
            for (id, _) in left {
                // Its sign-in can still be open. Only this service waits for it.
                let id = ServerId(id);
                if !attempted.contains(&id) && at.insert((id, false)) {
                    attempted.insert(id);
                    let host = host.clone();
                    tries.spawn(async move {
                        loops::whole(host.drop_keys(id)).await;
                        (id, false)
                    });
                }
            }
        }
        loops::point(&host, "connections");
        let next = again.iter().filter(|(id, _)| !at.contains(&(**id, true))).map(|(_, it)| it.0).min();
        let rests = next.map(|at| Duration::from_millis((at - nova_store::now()).max(1) as u64).min(decisions::TIMER));
        tokio::select! {
            // Finishing a failed removal must not by itself start the same removal again.
            () = host.servers.wake.notified() => attempted.clear(),
            Some(done) = tries.join_next() => match done {
                Ok(it) => _ = at.remove(&it),
                Err(_) => {}
            },
            () = sleep(rests.unwrap_or_default()), if rests.is_some() => {}
        }
    }
}

/// Whether a row is about what an agent may use.
pub fn turns(row: &Row) -> bool {
    matches!(row, Row::Server(_) | Row::Gone(nova_model::Gone::Server(_)) | Row::Room(_))
}
