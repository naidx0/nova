//! A computer offers only its own tools. There is no sign-in or program description on this line.
use super::*;
use nova_link::{Computer, Ear, Later, Line, Out};
use nova_mcp::client::allowed;
use nova_model::{
    ItemId, What,
    servers::{Across, FromService, Offered, ServiceCall},
};
use serde_json::json;
use tokio::time::{Instant as Now, timeout, timeout_at};

pub(crate) const AWAY: &str = "The other computer is away. Try again when it is back.";
pub(crate) const UNKNOWN: &str =
    "The other computer could not be reached in 45 seconds. Nothing was asked there. Try again.";
pub(crate) const OPENS: &str = "Nova is still opening the way to the other computers. Try again in a moment.";
/// How long one has to answer: for a list, and to open a line for a call as long as nobody knows whether it is away.
const ASK: Duration = Duration::from_secs(2);
const WANTED: Duration = Duration::from_secs(45);
const LOST: &str = "The other computer stopped answering. Check what happened before trying again.";

pub(super) struct Set {
    pub service: Offered,
    pub from: Option<(String, String)>,
}

pub(super) fn scope(w: &Write, thing: ThingId) -> Result<(WorkspaceId, bool)> {
    if rooms::table(w, thing)?.is_some() {
        return tools::refuse(NoCode::Forbidden, "This service cannot be used in a shared room.");
    }
    if door::behind(w, thing)?.is_some() {
        let words = "Another program started this session, so it does not get the person's services.";
        return tools::refuse(NoCode::Forbidden, words);
    }
    let space = w.thing(thing)?.ok_or_else(|| Error::No(failed(GONE)))?.workspace;
    Ok((space, health::reads(w, thing)?))
}

impl Set {
    pub fn key(&self, tool: &Value) -> String {
        let mut key = format!("{}/{}", self.service.name, search::choice(self.service.id, tool));
        if let Some((route, _)) = &self.from {
            key.push('@');
            key.push_str(route);
        }
        key
    }
}

// Keep the address out of an agent's answer, even when two computers have a service with the same name.
pub(crate) fn tag(peer: &Computer) -> String {
    Uuid::new_v5(&Uuid::NAMESPACE_OID, peer.id.as_bytes()).simple().to_string()[..16].to_owned()
}

fn public(id: ServerId, tool: &Value) -> Value {
    json!({"name":tool["name"], "description":tool["description"], "inputSchema":tool["inputSchema"],
           "annotations":{"readOnlyHint":allowed(tool,true)}, "version":search::choice(id,tool)})
}

pub(super) fn offers(w: &Write, workspace: WorkspaceId, reads: bool, away: bool) -> Result<Vec<Offered>> {
    let mut all = Vec::new();
    for it in w.servers()? {
        if !enabled(&it, workspace) || (away && it.works != Works::Yes) {
            continue;
        }
        let Some(mut list) = w.kept::<Vec<Value>>(TOOLS, it.id.0)? else { continue };
        list.retain(|t| allowed(t, reads || it.only_reads()));
        if away {
            for tool in &mut list {
                *tool = public(it.id, tool);
            }
        }
        if !list.is_empty() {
            all.push(Offered { id: it.id, name: it.name, tools: list });
        }
    }
    Ok(all)
}

// This stream has at most one call in flight. Dropping it abandons the reply, never resubmits the call.
pub(crate) struct Pipe {
    ear: Ear,
    line: Line,
    send: Later<'static, std::io::Result<()>>,
}

impl Pipe {
    /// Nothing was asked there yet, so it may take as many tries as it needs, until it is certain that the computer is away.
    pub(crate) async fn opens(peer: &Computer) -> Came<Self> {
        let once = || async { Self::open(peer).await.ok() };
        nova_link::until_known(&*peer.road, ASK, WANTED, once).await.map_err(|why| {
            failed(match why {
                nova_link::Missed::Away => AWAY,
                nova_link::Missed::Unknown => UNKNOWN,
            })
        })
    }

    pub(crate) async fn open(peer: &Computer) -> Came<Self> {
        let stream = peer.road.dial().await.map_err(|_| failed(AWAY))?;
        let (ear, line, send) = nova_link::open(stream);
        Ok(Self { ear, line, send: Box::pin(send) })
    }

    async fn request(&mut self, what: &Across) -> Came<FromService> {
        self.asks(what, LOST).await
    }

    /// `lost`: the words when the other end hangs up instead.
    pub(crate) async fn asks<T: serde::de::DeserializeOwned>(
        &mut self,
        what: &impl serde::Serialize,
        lost: &str,
    ) -> Came<T> {
        self.line.send(Out::words(what).map_err(|_| failed("This request is too large."))?);
        tokio::select! {
            _ = &mut self.send => Err(failed(lost)),
            reply = self.ear.next::<Came<T>>() => reply.map_err(|_| failed(lost))?,
        }
    }
}

impl Host {
    pub(crate) async fn computers(&self) -> Came<Vec<Computer>> {
        let Some(outside) = &self.outside else { return Ok(vec![]) };
        outside.paired().await.map_err(|_| failed(OPENS))
    }

    pub(super) async fn other_tools(&self, workspace: WorkspaceId, reads: bool) -> (Vec<Set>, bool) {
        let end = Now::now() + ASK;
        let Ok(Ok(computers)) = timeout_at(end, self.computers()).await else { return (vec![], true) };
        let mut jobs = JoinSet::new();
        let mut away = false;
        {
            let mut missed = crate::lock(&self.servers.away);
            missed.retain(|_, at| at.elapsed() < Duration::from_secs(30));
            for peer in computers {
                let route = tag(&peer);
                if let Some(at) = missed.get(&route)
                    && peer.road.last_read().is_none_or(|read| read <= at.into_std())
                {
                    away = true;
                    continue;
                }
                missed.remove(&route);
                jobs.spawn(async move {
                    let list = async {
                        let mut pipe = Pipe::open(&peer).await?;
                        pipe.request(&Across::ServiceList { workspace, reads }).await
                    };
                    let list = timeout_at(end, list).await;
                    // One that was only slow is asked again the next time.
                    let gone = !matches!(list, Ok(Ok(_))) && nova_link::is_gone(&*peer.road).await;
                    (route, list, gone)
                });
            }
        }
        let mut all = Vec::new();
        while let Some(result) = jobs.join_next().await {
            match result {
                Ok((route, Ok(Ok(FromService::List { computer, services })), _)) => {
                    for service in services {
                        all.push(Set { service, from: Some((route.clone(), computer.clone())) });
                    }
                }
                Ok((route, Err(_), true)) => {
                    crate::lock(&self.servers.away).insert(route, Now::now());
                    away = true;
                }
                _ => away = true,
            }
        }
        all.sort_by(|a, b| a.from.cmp(&b.from));
        (all, away)
    }

    pub(super) async fn call_there(
        self: &Arc<Self>,
        thing: ThingId,
        proof: &str,
        id: Uuid,
        tool: &str,
        arguments: Value,
    ) -> Result<Value> {
        let Some((server, (choice, route))) = tool.split_once('/').and_then(|(s, k)| Some((s, k.split_once('@')?)))
        else {
            return tools::refuse(NoCode::Invalid, search::CHANGED);
        };
        // add_servers numbers collisions after shortening the name.
        let base = server
            .rsplit_once('-')
            .filter(|(_, n)| (1..=10).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
            .map_or(server, |(name, _)| name);
        if base != paste::slug(base) || choice.len() != 16 || !choice.bytes().all(|b| b.is_ascii_hexdigit()) {
            return tools::refuse(NoCode::Invalid, search::CHANGED);
        }
        let key = ServerId(Uuid::new_v5(&Uuid::NAMESPACE_OID, format!("{server}@{route}").as_bytes()));
        let (workspace, reads, session) = self.write(Keep::Soon, |w| {
            let (space, reads) = scope(w, thing)?;
            let slot = self.passes.service(proof, key, space).ok_or_else(|| Error::No(failed(GONE)))?;
            Ok((space, reads, slot))
        })?;
        let call = async {
            let mut saved = session.remote.lock().await;
            // Time opening a line, excluding the preceding call in this session.
            let computers =
                timeout(ASK, self.computers()).await.map_err(|_| Error::No(failed(OPENS)))?.map_err(Error::No)?;
            let Some(peer) = computers.into_iter().find(|p| tag(p) == route) else {
                return tools::refuse(NoCode::Missing, AWAY);
            };
            // An idle line expects no reply. Notice a hangup before committing a new call to it.
            if let Some(pipe) = saved.as_mut() {
                tokio::select! {
                    biased;
                    _ = pipe.ear.frame() => *saved = None,
                    _ = std::future::ready(()) => {}
                }
            }
            let mut pipe = match saved.take() {
                Some(pipe) => pipe,
                None => Pipe::opens(&peer).await.map_err(Error::No)?,
            };
            self.write(Keep::Disk, |w| {
                if w.item(ItemId(id))?.is_some() {
                    return tools::refuse(NoCode::Failed, search::AGAIN_CALL);
                }
                if !self.passes.current(proof, key, &session)
                    || scope(w, thing)? != (workspace, reads)
                    || self.gave_up(thing, id)
                {
                    return tools::refuse(NoCode::Forbidden, search::OFF);
                }
                let me = self.me(w, thing)?;
                foreign::comes(w, thing, server)?;
                tools::did_as(w, &me, ItemId(id), What::Asked, None, server)
            })?;
            let request = Across::ServiceCall(ServiceCall {
                id,
                workspace,
                reads,
                server: server.into(),
                choice: choice.into(),
                arguments,
            });
            let reply = pipe.request(&request).await.map_err(Error::No)?;
            crate::lock(&self.servers.away).remove(route);
            let FromService::Answer(result) = reply else {
                return tools::refuse(NoCode::Failed, LOST);
            };
            *saved = Some(pipe);
            Ok(result.0)
        };
        self.unless(call, || {
            let mine = self.passes.current(proof, key, &session) && !self.gave_up(thing, id);
            if mine && self.write(Keep::Soon, |w| scope(w, thing))? == (workspace, reads) {
                return Ok(());
            }
            tools::refuse(NoCode::Forbidden, search::CANCELLED)
        })
        .await
    }

    pub(crate) async fn serve_tools(
        self: &Arc<Self>,
        mut request: Across,
        ear: &mut Ear,
        line: &Line,
        active: &(dyn Fn() -> bool + Send + Sync),
    ) {
        let mut opened = None;
        loop {
            if !active() {
                return;
            }
            let answer = match request {
                Across::ServiceList { workspace, reads } if opened.is_none() => self
                    .write(Keep::Soon, |w| offers(w, workspace, reads, true))
                    .map(|services| FromService::List { computer: self.me.name.clone(), services })
                    .map_err(crate::failed),
                Across::ServiceCall(call) => {
                    tokio::select! {
                        biased;
                        _ = ear.frame() => return,
                        result = self.take_order(call, &mut opened, active) => result,
                    }
                }
                _ => return,
            };
            let Ok(out) = Out::words(&answer) else { return };
            if !active() {
                return;
            }
            if !matches!(answer, Ok(FromService::Answer(_))) {
                // A revoked session closes here. Its last words must survive the close.
                line.end(Some(out));
                return std::future::pending().await;
            }
            line.send(out);
            // A session uses one line and one running program. Closing either end releases both.
            let off = self.once(|| opened.as_ref().is_some_and(|it| !self.still_on(it)).then_some(()));
            let next = async {
                tokio::select! {
                    reply = ear.next() => reply.ok(),
                    () = off => None,
                }
            };
            let Ok(Some(more)) = timeout(self.limits.idle, next).await else { return };
            request = more;
        }
    }

    fn still_on(self: &Arc<Self>, service: &Opened) -> bool {
        self.write(Keep::Soon, |w| service.enabled(w)).unwrap_or(false)
    }

    async fn take_order(
        self: &Arc<Self>,
        call: ServiceCall,
        opened: &mut Option<Opened>,
        active: &(dyn Fn() -> bool + Send + Sync),
    ) -> Came<FromService> {
        let ServiceCall { id, workspace, reads, server, choice, arguments } = call;
        let (it, old, folder) = self
            .write(Keep::Soon, |w| {
                let Some(it) = w.servers()?.into_iter().find(|it| it.name == server) else {
                    return tools::refuse(NoCode::Missing, search::CHANGED);
                };
                if !enabled(&it, workspace) || it.works != Works::Yes {
                    return tools::refuse(NoCode::Forbidden, search::OFF);
                }
                let list = w.kept::<Vec<Value>>(TOOLS, it.id.0)?.unwrap_or_default();
                let Some(old) = list.into_iter().find(|t| {
                    allowed(t, reads || it.only_reads()) && search::choice(it.id, &public(it.id, t)) == choice
                }) else {
                    return tools::refuse(NoCode::Forbidden, search::CHANGED);
                };
                Ok((it, old, tools::folder_of(self, w, workspace)?))
            })
            .map_err(crate::failed)?;
        let mut using = opened.as_ref().and_then(|it| it.line.used());
        if using.is_none() {
            fs::create_dir_all(&folder).map_err(|_| failed("The service folder could not be opened."))?;
            let ready = self
                .ready(&it, folder, reads || it.only_reads(), None)
                .await
                .map_err(|_| failed("Check the service on the computer where it was added."))?;
            if !active() || !self.write(Keep::Soon, |w| available(w, it.id, workspace)).map_err(crate::failed)? {
                return Err(failed(search::OFF));
            }
            let renew = ready.access.as_ref().map(|_| self.renewal(it.id));
            let new = self.one_for(&it, &ready, renew).await.map_err(|_| failed("The service did not start."))?;
            *opened = Some(Opened { server: it.id, workspace, line: new.line() });
            using = Some(new);
        }
        let (service, client) = opened.as_ref().zip(using).ok_or_else(|| failed(GONE))?;
        if (service.server, service.workspace) != (it.id, workspace) {
            return Err(failed(search::CHANGED));
        }
        let name = old["name"].as_str().ok_or_else(|| failed(GONE))?;
        let mut now = client.tools.iter().filter(|t| t["name"] == name);
        if now.next() != Some(&old) || now.next().is_some() {
            service.line.give_up();
            self.look_at_server(it.id);
            return Err(failed(search::CHANGED));
        }
        // Record only the call id. Neither its arguments nor its result belong in the other computer's log.
        self.write(Keep::Disk, |w| {
            if !active() || !service.enabled(w)? || !may_now(w, it.id, &old)? {
                return tools::refuse(NoCode::Forbidden, search::OFF);
            }
            remember(w, id)
        })
        .map_err(crate::failed)?;
        self.uses_server(None, it.id, "");
        let call = async {
            match client.call(name, &arguments).await {
                Ok(result) => Ok(FromService::Answer(nova_model::tools::ToolResult(result))),
                Err(Fault::Lost(_)) => {
                    service.line.give_up();
                    tools::refuse(NoCode::Failed, LOST)
                }
                Err(Fault::SignIn) => tools::refuse(NoCode::Failed, "Sign in again on the computer with this service."),
                Err(Fault::Says(_)) => tools::refuse(NoCode::Failed, "The service could not do that."),
            }
        };
        let may = || {
            let may = self.write(Keep::Soon, |w| may_now(w, it.id, &old)).unwrap_or(false);
            if active() && may && self.still_on(service) { Ok(()) } else { tools::refuse(NoCode::Failed, search::OFF) }
        };
        self.unless(call, may).await.map_err(crate::failed)
    }
}

struct Opened {
    server: ServerId,
    workspace: WorkspaceId,
    line: Arc<once::Line>,
}

impl Opened {
    fn enabled(&self, w: &Write) -> Result<bool> {
        available(w, self.server, self.workspace)
    }
}

// A switch in a different project changes the revision but leaves this session alone.
fn available(w: &Write, server: ServerId, workspace: WorkspaceId) -> Result<bool> {
    Ok(w.server(server)?.is_some_and(|it| it.works == Works::Yes && enabled(&it, workspace)))
}

/// Its switch can be turned while a call is on its way.
fn may_now(w: &Write, server: ServerId, tool: &Value) -> Result<bool> {
    Ok(w.server(server)?.is_some_and(|it| allowed(tool, it.only_reads())))
}

fn remember(w: &mut Write, id: Uuid) -> Result<()> {
    // Move the date and clear receipts in the same transaction. It must never move back.
    const DAY: u64 = 86_400_000;
    let saved = w.kept::<u64>("service-since", Uuid::nil())?.unwrap_or_default();
    // A fast clock on either one computer must not retire current calls on the other.
    let issued = (id.as_u128() >> 80) as u64;
    let day = issued.min(w.now.max(0) as u64) / DAY;
    let since = saved.max(day.saturating_sub(7) * DAY);
    let first = Uuid::from_u128((since as u128) << 80);
    if id.get_version_num() != 7 || id < first {
        return tools::refuse(NoCode::Invalid, "This call is too old. Check what happened before trying again.");
    }
    if w.kept::<bool>("service-call", id)?.is_some() {
        return tools::refuse(NoCode::Failed, search::AGAIN_CALL);
    }
    if since > saved {
        w.forget_before("service-call", first)?;
        w.keep("service-since", Uuid::nil(), Some(&since))?;
    }
    w.keep("service-call", id, Some(&true))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_fast_clock_on_the_shop_alone_cannot_stop_current_calls() {
        let dir = tempfile::tempdir().unwrap();
        let mut book = nova_store::Store::open(&dir.path().join("nova.db")).unwrap();
        book.write(Keep::Disk, |w| {
            w.now += 4 * 365 * 86_400_000i64;
            remember(w, Uuid::now_v7())
        })
        .unwrap();
        book.write(Keep::Disk, |w| remember(w, Uuid::now_v7())).unwrap();
    }

    #[test]
    fn retiring_a_receipt_cannot_reopen_a_purchase_even_after_the_clock_moves_back() {
        use nova_store::Store;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nova.db");
        let first = Uuid::now_v7();
        let later = Uuid::from_u128(first.as_u128() + ((8u128 * 86_400_000) << 80));
        {
            let mut book = Store::open(&path).unwrap();
            book.write(Keep::Disk, |w| remember(w, first)).unwrap();
            book.write(Keep::Disk, |w| {
                w.now += 8 * 86_400_000;
                remember(w, later)?;
                assert_eq!(w.all_kept::<bool>("service-call")?, [(later, true)]);
                Ok(())
            })
            .unwrap();
        }
        let mut book = Store::open(&path).unwrap();
        assert!(
            matches!(book.write(Keep::Disk, |w| remember(w, first)), Err(Error::No(no)) if no.words.contains("too old"))
        );
        assert!(
            matches!(book.write(Keep::Disk, |w| remember(w, later)), Err(Error::No(no)) if no.words.contains("already sent"))
        );
    }
}
