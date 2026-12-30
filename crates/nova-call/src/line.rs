//! The line to the engine, which can end and come again at any time. All that is asked can be asked again: it is done once.

use crate::{FORBIDDEN, NOBODY, code_of};
use nova_link::{Ear, Line, Local, Out, Road};
use nova_model::{
    No, NoCode, Since, ThingId,
    door::{Call, PLACE, Reply, Session, Told, VERSION},
};
use std::{io, path::Path, path::PathBuf, time::Duration};
use tokio::{
    task::JoinHandle,
    time::{Instant, sleep, timeout},
};

/// For so long it waits for an engine that was there and begins again.
const PATIENCE: Duration = Duration::from_secs(20);
/// For so long for one that says nothing at its door.
pub const HELLO: Duration = Duration::from_secs(10);
const AGAIN: Duration = Duration::from_millis(100);

/// Why it goes no further: how the program ends, and in words.
#[derive(Debug)]
pub struct Stop {
    pub code: u8,
    pub words: String,
}

impl Stop {
    pub fn new(code: u8, words: impl Into<String>) -> Self {
        Self { code, words: words.into() }
    }

    pub fn strange(reply: &Reply) -> Self {
        match reply {
            Reply::No(no) | Reply::Bye(no) => no.clone().into(),
            _ => Self::new(NOBODY, "Nova says something that this program does not know. Update the older one."),
        }
    }
}

impl From<No> for Stop {
    fn from(no: No) -> Self {
        Self::new(code_of(no.code), no.words)
    }
}

pub struct On {
    pub ear: Ear,
    line: Line,
    sends: JoinHandle<io::Result<()>>,
}

impl Drop for On {
    fn drop(&mut self) {
        self.sends.abort();
    }
}

impl On {
    pub async fn to(folder: &Path) -> io::Result<Self> {
        let stream = Local::of(folder)?.dial().await?;
        let (ear, line, send) = nova_link::open(stream);
        Ok(Self { ear, line, sends: tokio::spawn(send) })
    }

    pub fn says(&self, call: &impl serde::Serialize) -> Result<(), Stop> {
        self.line.send(Out::words(call).map_err(|e| Stop::new(crate::WORDS, e.to_string()))?);
        Ok(())
    }
}

fn nobody() -> Stop {
    let words = "Nova does not run, or it is closed to other programs. The person starts it (on a computer without a window \
                 with `nova start`) and opens it in the settings of Nova, or with `nova door open`.";
    Stop::new(NOBODY, words)
}

/// Asks for a key, and waits until the person says something. `asks` shows the digits.
pub async fn knocks(folder: &Path, name: &str, mut asks: impl FnMut(&str, &str)) -> Result<(String, String), Stop> {
    let mut on = On::to(&folder.join(PLACE)).await.map_err(|_| nobody())?;
    on.says(&Call::Knock { version: VERSION, name: name.into() })?;
    loop {
        match on.ear.next().await {
            Ok(Reply::Asks { name, code }) => asks(&name, &code),
            Ok(Reply::Key { name, key }) => return Ok((name, key)),
            Ok(other) => return Err(Stop::strange(&other)),
            Err(_) => return Err(Stop::new(NOBODY, "Nova went away before the person said something. Ask again.")),
        }
    }
}

pub struct Client {
    folder: PathBuf,
    key: String,
    on: Option<On>,
    /// It was let in once, so one that is not there now can come again.
    known: bool,
}

impl Client {
    pub fn new(folder: PathBuf, key: String) -> Self {
        Self { folder, key, on: None, known: false }
    }

    async fn enters(&self) -> Result<On, Option<Stop>> {
        let mut on = On::to(&self.folder.join(PLACE)).await.map_err(|_| None)?;
        on.says(&Call::Enter { version: VERSION, key: self.key.clone() })?;
        match timeout(HELLO, on.ear.next()).await {
            Ok(Ok(Reply::In { .. })) => Ok(on),
            Ok(Ok(other)) => Err(Some(Stop::strange(&other))),
            _ => Err(None),
        }
    }

    async fn on(&mut self) -> Result<&mut On, Stop> {
        if self.on.is_none() {
            let until = Instant::now() + if self.known { PATIENCE } else { Duration::ZERO };
            let on = loop {
                match self.enters().await {
                    Ok(on) => break on,
                    Err(Some(stop)) => return Err(stop),
                    Err(None) if Instant::now() >= until => return Err(nobody()),
                    Err(None) => sleep(AGAIN).await,
                }
            };
            (self.on, self.known) = (Some(on), true);
        }
        self.on.as_mut().ok_or_else(nobody)
    }

    /// One question and its answer, however often the line breaks in between.
    pub async fn asks(&mut self, call: &Call) -> Result<Reply, Stop> {
        loop {
            let on = self.on().await?;
            on.says(call)?;
            match on.ear.next().await {
                Ok(Reply::No(no) | Reply::Bye(no)) => return Err(no.into()),
                Ok(reply) => return Ok(reply),
                Err(e) if e.kind() == io::ErrorKind::InvalidData => return Err(Stop::new(NOBODY, e.to_string())),
                Err(_) => self.on = None,
            }
        }
    }

    /// Everything that happens there, once, until the session rests. Nothing when `told` wants no more.
    pub async fn follows(
        &mut self,
        thing: ThingId,
        after: u64,
        mut told: impl FnMut(Told) -> bool,
    ) -> Result<Option<Session>, Stop> {
        // What came since the last `UpTo` comes again after a break.
        let (mut since, mut part): (Option<Since>, Vec<Told>) = (None, vec![]);
        loop {
            let on = self.on().await?;
            on.says(&Call::Follow { thing, after, since })?;
            let mut again = std::mem::take(&mut part);
            loop {
                match on.ear.next().await {
                    Ok(Reply::Told(it)) => {
                        let known = again.iter().position(|was| *was == it).map(|at| again.swap_remove(at));
                        part.push(it.clone());
                        if known.is_none() && !told(it) {
                            return Ok(None);
                        }
                    }
                    Ok(Reply::UpTo(to)) => {
                        since = Some(to);
                        part.clear();
                    }
                    Ok(Reply::Over(it)) => return Ok(Some(it)),
                    Ok(Reply::No(no) | Reply::Bye(no)) => return Err(gone(no)),
                    Ok(other) => return Err(Stop::strange(&other)),
                    Err(e) if e.kind() == io::ErrorKind::InvalidData => return Err(Stop::new(NOBODY, e.to_string())),
                    Err(_) => break,
                }
            }
            part.append(&mut again);
            self.on = None;
        }
    }
}

fn gone(no: No) -> Stop {
    if no.code == NoCode::Forbidden { Stop::new(FORBIDDEN, no.words) } else { no.into() }
}
