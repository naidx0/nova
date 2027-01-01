//! Only the engine handles a refresh credential. It serializes reads, rotation and removal for each service.
use super::*;
use nova_mcp::{
    client::Renew,
    sign_in::{self, Grant},
};
use nova_model::servers::{Access, Visit};
use tokio::{sync::Mutex as Turn, time::timeout};

pub(super) const LOGIN: &str = "=login"; // '=' is never accepted in a pasted key name.
/// So long somebody who presses waits for what is just ending.
const SOON: Duration = Duration::from_secs(5);
pub(super) const AGAIN: &str = "Sign in again to use this service.";

/// One sentence for the person stands for many causes. The log of the engine says which one it was.
fn logs(why: &sign_in::Failed) {
    // Nobody reads it when there is no log, and that ends no sign-in.
    _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("sign-in to a service: {}\n", why.step));
}

impl Servers {
    pub(super) fn grant(&self, id: ServerId) -> Arc<Turn<()>> {
        let mut all = crate::lock(&self.grants);
        all.retain(|_, it| it.strong_count() > 0);
        if let Some(lock) = all.get(&id).and_then(std::sync::Weak::upgrade) {
            return lock;
        }
        let lock = Arc::new(Turn::new(()));
        all.insert(id, Arc::downgrade(&lock));
        lock
    }
}

pub(super) fn leave(w: &mut Write, id: ServerId, names: &[String]) -> Result<()> {
    if names.is_empty() {
        return Ok(());
    }
    let mut left: Vec<String> = w.kept(LEFT, id.0)?.unwrap_or_default();
    left.extend_from_slice(names);
    left.sort_unstable();
    left.dedup();
    w.keep(LEFT, id.0, Some(&left))
}

pub(super) fn forget(w: &mut Write, id: ServerId) -> Result<()> {
    leave(w, id, &[LOGIN.into()])
}

pub(super) fn needed(w: &mut Write, it: &mut Server, why: &str) -> Result<()> {
    decisions::nothing_goes(w, it.id)?;
    if it.login == Some(Login::Waiting) && it.apart {
        // Only the wider right was not given. It reads on as before.
        (it.login, it.works, it.trying, it.loading, it.writes, it.presses) =
            (Some(Login::Saved), Works::Trying, None, false, false, false);
        return Ok(());
    }
    if it.login == Some(Login::Saved) {
        forget(w, it.id)?;
        it.apart = false;
    }
    it.login =
        Some(if matches!(it.login, Some(Login::Saved | Login::Expired)) { Login::Expired } else { Login::Needed });
    (it.works, it.trying, it.loading) = (Works::No(why.into()), None, false);
    it.tools.clear();
    w.keep::<Vec<Value>>(TOOLS, it.id.0, None)
}

impl Host {
    fn failed_login(self: &Arc<Self>, id: ServerId, login: Login, words: &str) {
        _ = self.write(Keep::Disk, |w| {
            if let Some(mut it) = w.server(id)?.filter(|it| it.login == Some(login)) {
                needed(w, &mut it, words)?;
                w.put_server(it)?;
            }
            Ok(())
        });
    }

    /// Not after Cancel, switch-off or removal.
    fn signs_in(self: &Arc<Self>, id: ServerId) -> bool {
        let waits = self.write(Keep::Soon, |w| Ok(w.server(id)?.is_some_and(|it| it.login == Some(Login::Waiting))));
        matches!(waits, Ok(true))
    }

    pub(super) async fn sign_in(self: &Arc<Self>, id: ServerId) -> Came<Visit> {
        const RUNS: &str = "This sign-in is already in progress.";
        if self.signs_in(id) {
            return Err(failed(RUNS));
        }
        // One that was just cancelled still closes its port, and a key that is not needed any more leaves the store.
        let guard = timeout(SOON, self.servers.grant(id).lock_owned()).await.map_err(|_| failed(RUNS))?;
        let (address, more, app) = self
            .write(Keep::Disk, |w| {
                let mut it = w.server(id)?.ok_or(Error::No(no(NoCode::Missing, GONE)))?;
                let Reach::Address(address) = it.reach.clone() else {
                    return Err(Error::No(failed("This program does not offer sign-in.")));
                };
                if !it.keys.is_empty() || !it.asks() {
                    return Err(Error::No(failed("This service is not waiting for sign-in.")));
                }
                it.login = Some(Login::Waiting);
                // Until there is a page to press Allow on.
                (it.works, it.trying, it.loading) = (Works::Trying, None, true);
                let more = it.may() > May::Reads;
                w.put_server(it)?;
                Ok((address, more, w.kept::<String>(APP, id.0)?))
            })
            .map_err(|error| match error {
                Error::No(why) => why,
                other => crate::failed(other),
            })?;
        let begin = tokio::select! {
            () = self.once(|| (!self.signs_in(id)).then_some(())) => return Err(failed("Sign-in was cancelled.")),
            result = sign_in::begin(&address, more, app.as_deref()) => result,
        };
        let (visit, pending) = begin.map_err(|why| {
            logs(&why);
            self.failed_login(id, Login::Waiting, why.says);
            failed(why.says)
        })?;
        _ = self.write(Keep::Soon, |w| {
            if let Some(mut it) = w.server(id)?.filter(|it| it.login == Some(Login::Waiting)) {
                it.loading = false;
                w.put_server(it)?;
            }
            Ok(())
        });
        let host = self.clone();
        self.spawn(async move {
            let _guard = guard;
            let apart = pending.apart;
            let grant = tokio::select! {
                () = host.once(|| (!host.signs_in(id)).then_some(())) => return,
                result = pending.finish() => result,
            };
            let saved = match grant {
                Ok(grant) => host.save_login(id, &grant, apart).await,
                Err(why) => {
                    logs(&why);
                    Err(why.into())
                }
            };
            if let Err(why) = saved {
                host.failed_login(id, Login::Waiting, &why)
            }
        });
        Ok(visit)
    }

    async fn put_login(&self, id: ServerId, grant: &Grant) -> std::result::Result<(), String> {
        let secret = grant.encode()?;
        self.servers.keys(move |keys| keys.put(&account(id, LOGIN), &secret)).await
    }

    async fn save_login(self: &Arc<Self>, id: ServerId, grant: &Grant, apart: bool) -> std::result::Result<(), String> {
        let waiting =
            |w: &mut Write| w.server(id)?.filter(|it| it.login == Some(Login::Waiting)).ok_or(Error::No(failed(GONE)));
        // A crash after the key is written must leave a way to remove it.
        self.write(Keep::Disk, |w| {
            waiting(w)?;
            forget(w, id)
        })
        .map_err(|_| NO_STORE)?;
        self.put_login(id, grant).await?;
        self.write(Keep::Disk, |w| {
            let mut it = waiting(w)?;
            let mut left: Vec<String> = w.kept(LEFT, id.0)?.unwrap_or_default();
            left.retain(|name| name != LOGIN);
            w.keep(LEFT, id.0, Some(&left).filter(|left| !left.is_empty()))?;
            it.login = Some(Login::Saved);
            let now = w.now;
            w.keep(SINCE, id.0, Some(&now))?;
            // The switch can have been turned while the browser asked.
            it.apart = apart;
            it.is_tried_anew();
            w.put_server(it)
        })
        .map_err(|_| NO_STORE.into())
    }

    pub(super) fn renewal(self: &Arc<Self>, id: ServerId) -> Renew {
        let host = Arc::downgrade(self);
        Arc::new(move |refused| {
            let host = host.upgrade();
            Box::pin(async move { host.ok_or(GONE)?.access(id, Some(refused)).await })
        })
    }

    pub(super) async fn access(
        self: &Arc<Self>,
        id: ServerId,
        refused: Option<Uuid>,
    ) -> std::result::Result<Access, String> {
        let _guard = self.servers.grant(id).lock_owned().await;
        let current = || {
            self.write(Keep::Soon, |w| {
                let it = w.server(id)?.filter(|it| it.on && it.login == Some(Login::Saved));
                Ok(it.and_then(|it| if let Reach::Address(url) = it.reach { Some(url) } else { None }))
            })
            .ok()
            .flatten()
        };
        let address = current().ok_or(GONE)?;
        let saved = self.servers.keys(move |keys| keys.get(&account(id, LOGIN))).await;
        if let Err(why) = &saved
            && why == nova_keys::OLDER
        {
            self.failed_login(id, Login::Saved, why);
        }
        let Some(mut grant) = saved?.and_then(|value| Grant::saved(&value, &address).ok()) else {
            self.failed_login(id, Login::Saved, AGAIN);
            return Err(AGAIN.into());
        };
        // Another relay may already have exchanged this exact grant while this one waited.
        if grant.expired() || refused == Some(grant.access().grant) {
            let Some(new) = grant.renew().await.inspect_err(logs)? else {
                self.failed_login(id, Login::Saved, AGAIN);
                return Err(AGAIN.into());
            };
            if current().as_ref() != Some(&address) {
                return Err(GONE.into());
            }
            if let Err(why) = self.put_login(id, &new).await {
                self.failed_login(id, Login::Saved, &why);
                return Err(why);
            }
            grant = new;
        }
        if current().as_ref() != Some(&address) {
            return Err(GONE.into());
        }
        Ok(grant.access())
    }
}
