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
<<<<<<< the-base
/// So much room a line keeps for what comes next.
const ROOM: usize = 64 << 10;
/// After so many bytes that went past a list, one part of it has its turn.
const TURN: usize = 512 << 10;
||||||| 993d694b1b
=======
/// So much room a line keeps for what comes next.
const ROOM: usize = 64 << 10;
>>>>>>> as-it-was

/// A frame ready to go. Cheap to give to many lines.
#[derive(Clone)]
pub struct Out {
    all: Arc<[u8]>,
    ahead: bool,
}

impl Out {
    /// Fails only when it is too big.
    pub fn words(value: &impl Serialize) -> io::Result<Self> {
        let mut all = vec![0; HEAD];
        serde_json::to_writer(&mut all, value)?;
        let length = all.len() - HEAD;
        if length > MAX {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "too much for one frame"));
        }
        all[..HEAD].copy_from_slice(&(length as u32).to_le_bytes());
        Ok(Self { all: all.into(), ahead: false })
    }

    /// This may go past the parts of a list, and past what has to stay behind them. Only for what says nothing about how
    /// far the other side has the list.
    pub fn ahead(self) -> Self {
        Self { ahead: true, ..self }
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
                let next = waiting.next();
                if next.is_some() {
                    queue.room.notify_one();
                }
                (next, waiting.ended)
            };
            match next {
                Some(next) => tokio::select! {
                    done = to.write_all(&next.all) => done?,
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
                let length = u32::from_le_bytes([self.got[0], self.got[1], self.got[2], self.got[3]]) as usize;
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

#[derive(Clone, Copy, PartialEq)]
enum Is {
    Answer,
    /// The other side did not ask for it.
    News,
    /// Of a list that came in many frames.
    Part,
}

struct Frame {
    out: Out,
    is: Is,
    /// Counts all frames of this line.
    n: u64,
}

#[derive(Default)]
struct Waiting {
    frames: VecDeque<Frame>,
    /// The parts of a list, and in order behind them all that came later and may not go past them.
    list: VecDeque<Frame>,
    said: u64,
    /// What waits of answers and news. A list is not in it.
    bytes: usize,
    /// How many of them are news.
    news: usize,
    /// How many parts of a list wait.
    parts: usize,
    /// How many bytes went past the list since it had its turn.
    past: usize,
    ended: bool,
}

impl Waiting {
    fn put(&mut self, out: Out, is: Is) {
        self.said += 1;
        match is {
            Is::Part => self.parts += 1,
            Is::Answer | Is::News => self.bytes += out.all.len(),
        }
        self.news += if is == Is::News { out.all.len() } else { 0 };
        let behind = is == Is::Part || !out.ahead && !self.list.is_empty();
        let frame = Frame { out, is, n: self.said };
        if behind { self.list.push_back(frame) } else { self.frames.push_back(frame) }
    }

    /// In the order in which they were put, except that what may go past a part of a list does. Of the rest nothing ever
    /// goes past anything: what says how far the other side has the list must not come before it.
    fn next(&mut self) -> Option<Out> {
        let of_list = match (self.list.front(), self.frames.front()) {
            (Some(list), Some(other)) => list.n < other.n && (list.is != Is::Part || self.past >= TURN),
            (list, _) => list.is_some(),
        };
        let Frame { out, is, .. } = if of_list { &mut self.list } else { &mut self.frames }.pop_front()?;
        let long = out.all.len();
        self.past = if of_list || self.list.is_empty() { 0 } else { self.past + long };
        match is {
            Is::Part => self.parts -= 1,
            Is::Answer | Is::News => self.bytes -= long,
        }
        self.news -= if is == Is::News { long } else { 0 };
        Some(out)
    }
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
        self.put(out, Is::Answer);
    }

    /// Of a list that comes in many frames. Whoever puts another list waits for `listed` first.
    pub fn part(&self, out: Out) {
        self.put(out, Is::Part);
    }

    /// Waits until the other side has taken most of what it got. Who asks and does not read is not worth more answers. A
    /// list does not count: there is only one, and what is asked for meanwhile goes past it.
    pub async fn room(&self) {
        while self.0.lock().bytes > BEHIND {
            self.0.room.notified().await;
        }
    }

    /// Waits until no part of a list waits any more. Otherwise who asks for it again and again and does not read would have
    /// it here as often.
    pub async fn listed(&self) {
        while self.0.lock().parts > 0 {
            self.0.room.notified().await;
        }
    }

    pub fn news(&self, out: Out) {
        self.put(out, Is::News);
    }

    fn put(&self, out: Out, is: Is) {
        let mut waiting = self.0.lock();
        if !waiting.ended {
            waiting.put(out, is);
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
        *waiting = Waiting { ended: true, ..Waiting::default() };
        last.into_iter().for_each(|out| waiting.put(out, Is::Answer));
        self.0.wake.notify_one();
    }
}
<<<<<<< the-base

#[cfg(test)]
mod tests {
    use super::*;

    fn words(what: &str) -> Out {
        Out::words(&what).unwrap()
    }

    fn all(waiting: &mut Waiting) -> Vec<String> {
        let out = |out: Out| serde_json::from_slice(&out.all[HEAD..]).unwrap();
        std::iter::from_fn(|| waiting.next().map(out)).collect()
    }

    #[test]
    fn only_what_may_goes_past_a_list_and_the_rest_keeps_its_order() {
        let mut it = Waiting::default();
        it.put(words("row before"), Is::News);
        it.put(words("words before").ahead(), Is::News);
        it.put(words("part 1"), Is::Part);
        it.put(words("part 2"), Is::Part);
        it.put(words("reply 1").ahead(), Is::Answer);
        it.put(words("row"), Is::News);
        it.put(words("reply 2").ahead(), Is::Answer);
        it.put(words("fence"), Is::Answer);
        let order = ["row before", "words before", "reply 1", "reply 2", "part 1", "part 2", "row", "fence"];
        assert_eq!(all(&mut it), order);
        assert_eq!((it.bytes, it.news, it.parts, it.past), (0, 0, 0, 0));
        // Once the last part is on its way nothing goes past anything.
        it.put(words("part"), Is::Part);
        it.put(words("row"), Is::News);
        it.put(words("words").ahead(), Is::News);
        assert_eq!(all(&mut it), ["words", "part", "row"]);
        it.put(words("part"), Is::Part);
        it.put(words("row"), Is::News);
        it.next();
        it.put(words("words").ahead(), Is::News);
        it.put(words("another row"), Is::News);
        assert_eq!(all(&mut it), ["row", "words", "another row"]);
    }

    #[test]
    fn a_list_has_its_turn_however_much_goes_past_it() {
        let mut it = Waiting::default();
        let long = "x".repeat(100 << 10);
        it.put(words(&long).ahead(), Is::Answer);
        (0..3).for_each(|_| it.put(words("part"), Is::Part));
        it.put(words("row"), Is::News);
        (0..30).for_each(|_| it.put(words(&long).ahead(), Is::Answer));
        let all = all(&mut it);
        let at: Vec<_> = all.iter().enumerate().filter(|(_, it)| it.len() < 10).map(|(at, _)| at).collect();
        // The first one was there before the list. After every 512 KB comes a part, and what stood behind them with the last.
        assert_eq!(at, [6, 13, 20, 21]);
        assert_eq!(all[21], "row");
    }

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
||||||| 993d694b1b
=======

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
>>>>>>> as-it-was
