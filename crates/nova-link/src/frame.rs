use crate::{Stream, tasks};
use bytes::{Buf, BytesMut};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    collections::VecDeque,
    future::Future,
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, ReadHalf},
    sync::Notify,
};

/// The most one frame may hold.
pub const MAX: usize = 16 << 20;
/// How much news may wait for one reader. One that is further behind is better off starting again.
const BEHIND: usize = 8 << 20;
/// How long a line that has ended waits for a reader that does not read.
const LAST: Duration = Duration::from_secs(2);
/// A frame is its length (four bytes, low first) and that many bytes of JSON.
const HEAD: usize = 4;
/// So much room a line keeps for what comes next.
const ROOM: usize = 64 << 10;

/// MEASUREMENT ONLY: deflate each frame above a kilobyte alone, no history between frames.
pub static SQUEEZE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const SMALLER: u32 = 1 << 31;
/// MEASUREMENT ONLY: large parts of the list let everything else go first.
pub static LANE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A frame ready to go. Cheap to give to many lines.
#[derive(Clone)]
pub struct Out(Arc<[u8]>);

impl Out {
    /// Fails only when it is too big.
    pub fn words(value: &impl Serialize) -> io::Result<Self> {
        let mut all = vec![0; HEAD];
        serde_json::to_writer(&mut all, value)?;
        let length = all.len() - HEAD;
        if length > MAX {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "too much for one frame"));
        }
        if length > 1024 && SQUEEZE.load(std::sync::atomic::Ordering::Relaxed) {
            let mut to = flate2::write::DeflateEncoder::new(vec![0; HEAD], flate2::Compression::fast());
            io::Write::write_all(&mut to, &all[HEAD..])?;
            let mut out = to.finish()?;
            let length = (out.len() - HEAD) as u32 | SMALLER;
            out[..HEAD].copy_from_slice(&length.to_le_bytes());
            return Ok(Self(out.into()));
        }
        all[..HEAD].copy_from_slice(&(length as u32).to_le_bytes());
        Ok(Self(all.into()))
    }
}

/// One connection: what comes in, where to send, and the work of sending, which someone has to run.
pub fn open(stream: Box<dyn Stream>) -> (Ear, Line, impl Future<Output = io::Result<()>> + Send) {
    let (from, mut to) = tokio::io::split(stream);
    let line = Line(Arc::default());
    let queue = line.0.clone();
    let send = async move {
        loop {
            let (next, ended) = {
                let mut waiting = queue.lock();
                let next = waiting.frames.pop_front().or_else(|| waiting.later.pop_front());
                if let Some((out, news)) = &next {
                    waiting.bytes -= out.0.len();
                    waiting.news -= if *news { out.0.len() } else { 0 };
                    queue.room.notify_one();
                }
                (next, waiting.ended)
            };
            match next {
                Some((next, _)) => tokio::select! {
                    done = to.write_all(&next.0) => done?,
                    () = queue.given_up() => return Err(io::ErrorKind::TimedOut.into()),
                },
                None if ended => return to.shutdown().await,
                None => queue.wake.notified().await,
            }
        }
    };
    (Ear { from, got: BytesMut::new() }, line, send)
}

pub struct Ear {
    from: ReadHalf<Box<dyn Stream>>,
    got: BytesMut,
}

impl Ear {
    /// The next frame. Nothing is lost when this is dropped while it waits.
    pub async fn frame(&mut self) -> io::Result<BytesMut> {
        loop {
            if self.got.len() >= HEAD {
                let word = u32::from_le_bytes([self.got[0], self.got[1], self.got[2], self.got[3]]);
                let length = (word & !SMALLER) as usize;
                if length > MAX {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "not a frame"));
                }
                if self.got.len() >= HEAD + length {
                    self.got.advance(HEAD);
                    let frame = self.got.split_to(length);
                    // Both are one piece of memory, and the line would keep all of it for as long as it stands.
                    if length > ROOM {
                        self.got = BytesMut::from(&self.got[..]);
                    }
                    if word & SMALLER != 0 {
                        let mut out = vec![];
                        io::Read::read_to_end(&mut flate2::read::DeflateDecoder::new(&frame[..]), &mut out)?;
                        return Ok(BytesMut::from(&out[..]));
                    }
                    return Ok(frame);
                }
            }
            self.got.reserve(16 << 10);
            if self.from.read_buf(&mut self.got).await? == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
    }

    pub async fn next<T: DeserializeOwned>(&mut self) -> io::Result<T> {
        Ok(serde_json::from_slice(&self.frame().await?)?)
    }
}

/// Where to put what the other side should get. Never waits.
#[derive(Clone)]
pub struct Line(Arc<Queue>);

#[derive(Default)]
struct Queue {
    waiting: Mutex<Waiting>,
    wake: Notify,
    room: Notify,
}

#[derive(Default)]
struct Waiting {
    /// Each with whether it is news: something the other side did not ask for.
    frames: VecDeque<(Out, bool)>,
    later: VecDeque<(Out, bool)>,
    bytes: usize,
    /// How many of them are news.
    news: usize,
    ended: bool,
}

impl Queue {
    /// The line has ended and the other side had its time to take what was on the way.
    async fn given_up(&self) {
        while !self.lock().ended {
            self.wake.notified().await;
        }
        tasks::time::sleep(LAST).await;
    }

    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Line {
    /// An answer. However much was asked for, nobody is behind because of it.
    pub fn send(&self, out: Out) {
        self.put(out, false);
    }

    /// Waits until the other side has taken most of what it got. Who asks and does not read is not worth more answers.
    pub async fn room(&self) {
        while self.0.lock().bytes > BEHIND {
            self.0.room.notified().await;
        }
    }

    pub fn news(&self, out: Out) {
        self.put(out, true);
    }

    fn put(&self, out: Out, news: bool) {
        let mut waiting = self.0.lock();
        if !waiting.ended {
            waiting.bytes += out.0.len();
            waiting.news += if news { out.0.len() } else { 0 };
            let list = LANE.load(std::sync::atomic::Ordering::Relaxed)
                && out.0.len() > 20_000
                && (out.0[HEAD..].starts_with(b"{\"rows\"") || out.0[HEAD..].starts_with(b"{\"got\""));
            if list { waiting.later.push_back((out, news)) } else { waiting.frames.push_back((out, news)) }
            self.0.wake.notify_one();
        }
    }

    /// More news waits for the other side than it is worth: better to end the line and let it ask again.
    pub fn behind(&self) -> bool {
        self.0.lock().news > BEHIND
    }

    /// How many bytes of news still wait for the other side.
    pub fn waiting(&self) -> usize {
        self.0.lock().news
    }

    /// Forgets what still waits, sends this, and ends the sending.
    pub fn end(&self, last: Option<Out>) {
        let mut waiting = self.0.lock();
        waiting.ended = true;
        (waiting.bytes, waiting.news) = (last.as_ref().map_or(0, |out| out.0.len()), 0);
        waiting.frames = last.into_iter().map(|out| (out, false)).collect();
        self.0.wake.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An agent looked at one picture, and its program of ours had room for the next one until it ended.
    #[tokio::test]
    async fn a_line_gives_the_room_of_a_large_frame_back() -> io::Result<()> {
        let (here, there) = tokio::io::duplex(ROOM);
        let (mut ear, ..) = open(Box::new(here));
        let (_, line, send) = open(Box::new(there));
        tokio::spawn(send);
        let all = ["x".repeat(3 << 20), "small".into(), "y".repeat(5 << 20), "last".into()];
        for words in &all {
            line.send(Out::words(words)?);
        }
        for words in &all {
            assert!(ear.next::<String>().await? == *words, "another one came");
            assert!(ear.got.capacity() <= 2 * ROOM, "{} bytes behind {}", ear.got.capacity(), words.len());
        }
        Ok(())
    }
}
