//! Read only the made-up guest's application bytes, before the link or desk filters them.
use crate::{Result, issue};
use nova_link::{Later, Road, Stream};
use nova_model::{Down, PersonId, Row, ThingId};
use std::{
    io,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use uuid::Uuid;

pub const VISITOR: PersonId = PersonId(Uuid::from_u128(714));
pub const PRIVATE: &str = "violet-ginger-7";
pub const PUBLIC: &str = "violet-ginger-6";

#[derive(Default)]
pub struct Seen {
    pub public: AtomicUsize,
    private: AtomicUsize,
}

impl Seen {
    pub fn check(&self) -> Result<()> {
        if self.private.load(Ordering::Relaxed) > 0 {
            return Err(issue("guest", "the guest received private words"));
        }
        Ok(())
    }
}

pub struct Watched {
    pub road: nova_road::Road,
    pub seen: Arc<Seen>,
    pub plant: bool,
}

impl Road for Watched {
    fn welcome_in(&self) -> Duration {
        self.road.welcome_in()
    }

    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let stream = self.road.dial().await?;
            Ok(Box::new(Observe { stream, seen: self.seen.clone(), plant: self.plant, matched: 0 }) as Box<dyn Stream>)
        })
    }
}

struct Observe {
    stream: Box<dyn Stream>,
    seen: Arc<Seen>,
    plant: bool,
    matched: usize,
}

impl AsyncRead for Observe {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        std::task::ready!(Pin::new(&mut self.stream).poll_read(cx, buf))?;
        // This prefix starts with a letter that never occurs again in it. A read can stop at any byte.
        let prefix = b"violet-ginger-";
        for byte in &mut buf.filled_mut()[before..] {
            if self.matched == prefix.len() {
                if *byte == b'6' && self.plant {
                    *byte = b'7';
                }
                match *byte {
                    b'6' => {
                        self.seen.public.fetch_add(1, Ordering::Relaxed);
                    }
                    b'7' => {
                        self.seen.private.fetch_add(1, Ordering::Relaxed);
                    }
                    _ => {}
                }
                self.matched = 0;
            }
            self.matched =
                if *byte == prefix[self.matched] { self.matched + 1 } else { usize::from(*byte == prefix[0]) };
        }
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Observe {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, data: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, data)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

pub fn visible(thread: ThingId, person: PersonId, down: &Down) -> Result<()> {
    let allowed = match down {
        Down::Welcome { nova, .. } => nova.0.is_nil(),
        Down::Rows { rows, .. } => rows.iter().all(|row| match row {
            Row::Thing(t) => t.id == thread && t.from.is_none(),
            Row::Workspace(w) => w.name == "Shared" && w.folder.is_none(),
            Row::Room(r) => r.thing == thread && r.me == Some(person) && r.shared.is_empty(),
            _ => false,
        }),
        Down::Items { thing, items, .. } => *thing == thread && items.iter().all(|i| i.thing == thread),
        Down::Grow { thing, .. } => *thing == thread,
        Down::Got { .. } | Down::Done { .. } | Down::NotOpen { .. } | Down::Bye { .. } => true,
        _ => false,
    };
    if !allowed {
        return Err(issue("guest", "an update outside the room reached the guest"));
    }
    Ok(())
}
