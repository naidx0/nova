//! Frames and connections. `Local` reaches a host on this computer; an encrypted link between computers will be another
//! `Road` and `Door`. `connect` is what a window uses: it stays connected by itself and loses nothing on the way.

mod asks;
mod brief;
mod client;
mod frame;
#[cfg(not(target_arch = "wasm32"))]
mod local;
#[cfg(not(target_arch = "wasm32"))]
mod newest;

pub use asks::{Missed, is_gone, until_known};
pub use brief::{Greeting, Told};
pub use client::{Refusal, WindowSender, connect, connect_to, connect_waking, connect_window};
pub use frame::{Ear, Line, MAX, Out, open};
#[cfg(not(target_arch = "wasm32"))]
pub use local::{Local, LocalDoor};
#[cfg(not(target_arch = "wasm32"))]
pub use newest::{Follows, Stands, follow};
pub use nova_model::{AWAY, COMING};

use std::{future::Future, io, pin::Pin};
use tokio::io::{AsyncRead, AsyncWrite};

/// A browser has no tokio to run in, only its own timers and tasks.
mod tasks {
    #[cfg(target_arch = "wasm32")]
    pub use n0_future::{task::spawn, time};
    #[cfg(not(target_arch = "wasm32"))]
    pub use tokio::{spawn, time};
}

pub type Later<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Bytes both ways, in order.
pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin + 'static {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin + 'static> Stream for T {}

/// A way to a host.
pub trait Road: Send + Sync + 'static {
    /// A live window may have heard from this computer since another request timed out.
    fn last_read(&self) -> Option<std::time::Instant> {
        None
    }

    /// How long the first reply may take on an open line.
    fn welcome_in(&self) -> std::time::Duration {
        client::WELCOME
    }

    /// After a break the window hears only so much later that something is wrong, and nothing when it is back before.
    fn patience(&self) -> std::time::Duration {
        std::time::Duration::ZERO
    }

    /// Ends as soon as it is certain that the computer there is away, and never before. This is the one place that says so:
    /// whoever wants to call a computer away, or to refuse something because it is, waits for it. An engine on this computer
    /// that does not answer is gone at once.
    fn gone(&self) -> Later<'_, ()> {
        Box::pin(std::future::ready(()))
    }

    /// Ends when that computer says that it is awake. Whoever rests between two dials then dials at once.
    fn calls(&self) -> Later<'_, ()> {
        Box::pin(std::future::pending())
    }

    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>>;
}

/// Authority comes from the door, never from the words on the stream.
pub struct Accepted {
    pub stream: Box<dyn Stream>,
    /// A guest can use only this thread.
    pub thread: Option<nova_model::ThingId>,
    /// The public id of the device at the other end. Nothing: a window on this computer.
    pub who: Option<String>,
    /// Check even for words already buffered when a device was removed.
    pub active: Box<dyn Fn() -> bool + Send + Sync>,
}

/// What a door to other computers knows about the way to it.
pub trait Outside: Send + Sync {
    /// Asks now, for real. Nothing: nobody was ever let in, so no way is used.
    fn look(&self) -> Later<'_, io::Result<Option<Way>>>;

    /// Pairs with the computer that made this link and these digits.
    fn join(&self, _link: String, _digits: String) -> Later<'_, io::Result<()>> {
        Box::pin(async { Err(io::ErrorKind::Unsupported.into()) })
    }

    /// Whether anything goes out from here, asked now. Where nobody can tell it does.
    fn online(&self) -> Later<'_, bool> {
        Box::pin(async { true })
    }

    /// This computer goes to sleep, or its engine ends: who is connected hears that at once. Nothing is waited for.
    fn leaves(&self) {}

    /// It is awake again: the computers of the person hear that, and all that is looked for is dialled at once.
    fn back(&self) -> Later<'_, ()> {
        Box::pin(std::future::ready(()))
    }

    /// Roads this engine is allowed to take. The far door still checks the grant on every line.
    fn paired(&self) -> Later<'_, io::Result<Vec<Computer>>> {
        Box::pin(async { Ok(vec![]) })
    }

    /// Whether this one of the person's devices, by its public id, may still come in. While nobody knows it may.
    fn lets_in(&self, _who: &str) -> bool {
        true
    }
}

pub struct Computer {
    pub id: String,
    pub road: Box<dyn Road>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Way {
    /// How many relays there are to choose from, and whether one of them answered.
    pub relays: usize,
    pub open: bool,
    /// The public ids of all that may come in.
    pub may: Vec<String>,
}

/// Writes down what happened, for the person who looks why something is not as it should be. No name, address or key.
pub type Says = std::sync::Arc<dyn Fn(&str) + Send + Sync>;

/// Where a host lets windows in. Whoever comes out of it has been checked. An error is its end: after one nobody comes in
/// here any more.
pub trait Door: Send + 'static {
    /// Only connections with full access may come out here.
    fn next(&mut self) -> Later<'_, io::Result<Box<dyn Stream>>>;

    fn outside(&self) -> Option<std::sync::Arc<dyn Outside>> {
        None
    }

    /// Where it says what becomes of it and of its lines. It is told before it lets the first one in.
    fn logs_to(&mut self, _to: Says) {}

    fn admit(&mut self) -> Later<'_, io::Result<Accepted>> {
        Box::pin(async {
            Ok(Accepted { stream: self.next().await?, thread: None, who: None, active: Box::new(|| true) })
        })
    }
}
