//! A server that says that it keeps nothing from one call to the next runs once for all sessions that would start it with
//! the same words, in the same folder and with the same keys. Any other one runs for each session alone.
//!
//! Only the program is shared. What a session may is asked for each call, before it comes here.
use super::*;
use nova_mcp::client::Renew;
use std::sync::Weak;

/// A server that runs. It ends when no session holds it any more, and one for all also when nobody asks it for a while.
pub(super) struct Line {
    pub client: Client,
    now: Mutex<Now>,
}

struct Now {
    calls: usize,
    last: Instant,
    /// It takes no call any more. Those that are on their way go on.
    over: bool,
}

/// Somebody asks it something. For so long it is not stopped.
pub(super) struct Use(Arc<Line>);

impl Line {
    fn new(client: Client) -> Arc<Self> {
        Arc::new(Self { client, now: Mutex::new(Now { calls: 0, last: Instant::now(), over: false }) })
    }

    pub fn used(self: &Arc<Self>) -> Option<Use> {
        let mut now = crate::lock(&self.now);
        if now.over {
            return None;
        }
        now.calls += 1;
        Some(Use(self.clone()))
    }

    /// Who asks next gets another one. One that is gone or silent for one call is that for others too.
    pub fn give_up(&self) {
        crate::lock(&self.now).over = true;
    }

    /// How long until it is looked again whether anybody asks it. Nothing when it has ended.
    fn rests(&self, most: Duration) -> Option<Duration> {
        let mut now = crate::lock(&self.now);
        let left = if now.calls > 0 { most } else { most.saturating_sub(now.last.elapsed()) };
        now.over |= left.is_zero();
        if now.over && now.calls == 0 {
            self.client.end();
        }
        (!now.over).then_some(left)
    }
}

impl Use {
    pub fn line(&self) -> Arc<Line> {
        self.0.clone()
    }
}

impl std::ops::Deref for Use {
    type Target = Client;

    fn deref(&self) -> &Client {
        &self.0.client
    }
}

impl Drop for Use {
    fn drop(&mut self) {
        let mut now = crate::lock(&self.0.now);
        now.calls -= 1;
        now.last = Instant::now();
        if now.over && now.calls == 0 {
            self.0.client.end();
        }
    }
}

/// The one that was started last for each way to start one. Who starts the first holds the lock meanwhile, so all others
/// who come at the same moment wait for that one.
#[derive(Default)]
pub(super) struct Lines(Mutex<HashMap<Uuid, Place>>);

type Place = Arc<tokio::sync::Mutex<Last>>;

#[derive(Default)]
struct Last {
    line: Weak<Line>,
    /// When one did not start, and why. For those who waited for that one.
    no: Option<(Instant, Fault)>,
}

impl Lines {
    fn place(&self, id: ServerId, ready: &Ready) -> Place {
        // Only a hash, so no key stays here.
        let words = serde_json::json!([ready.reach, ready.with, ready.folder]).to_string();
        let mut all = crate::lock(&self.0);
        // One that somebody works with now cannot be looked into, and stays.
        all.retain(|_, it| Arc::strong_count(it) > 1 || it.try_lock().is_ok_and(|it| it.line.strong_count() > 0));
        all.entry(Uuid::new_v5(&id.0, words.as_bytes())).or_default().clone()
    }
}

impl Host {
    /// One that runs, if there is one for everybody, and otherwise a new one.
    pub(super) async fn one_for(
        self: &Arc<Self>,
        it: &Server,
        ready: &Ready,
        renew: Option<Renew>,
    ) -> std::result::Result<Use, Fault> {
        if matches!(ready.reach, Reach::Address(_)) {
            return self.new_line(it, ready, renew).await;
        }
        let place = self.servers.lines.place(it.id, ready);
        let came = Instant::now();
        let mut last = place.lock().await;
        if let Some((at, why)) = &last.no
            && *at >= came
        {
            return Err(why.clone());
        }
        if let Some(line) = last.line.upgrade() {
            if line.client.alone() {
                // Nobody waits for one that is not for them.
                drop(last);
                let new = self.new_line(it, ready, renew).await?;
                place.lock().await.line = Arc::downgrade(&new.0);
                return Ok(new);
            }
            if let Some(it) = line.used() {
                return Ok(it);
            }
        }
        let new = self.new_line(it, ready, renew).await;
        match &new {
            Ok(new) => last.line = Arc::downgrade(&new.0),
            Err(why) => last.no = Some((Instant::now(), why.clone())),
        }
        new
    }

    async fn new_line(
        self: &Arc<Self>,
        it: &Server,
        ready: &Ready,
        renew: Option<Renew>,
    ) -> std::result::Result<Use, Fault> {
        let client = Client::opening(ready, renew).await?;
        if client.tools != ready.tools {
            self.checked(it, Ok(&client)).map_err(|e| Fault::Says(crate::failed(e).words))?;
        }
        let line = Line::new(client);
        let new = line.used().ok_or_else(|| Fault::Lost(GONE.into()))?;
        if !line.client.alone() {
            let (line, most) = (Arc::downgrade(&line), self.limits.unused());
            self.spawn(async move {
                while let Some(left) = line.upgrade().and_then(|it| it.rests(most)) {
                    sleep(left).await;
                }
            });
        }
        Ok(new)
    }
}
