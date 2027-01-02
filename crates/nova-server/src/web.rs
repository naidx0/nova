#![cfg(target_os = "linux")]
//! The requests that `update` makes, with the encryption that the engine has in it. `nova_setup::get` takes that of the
//! system, which a small server may not have, and which a program that runs on any Linux cannot load. Who can be trusted is
//! still what the system says.

use nova_setup::{Places, Reply};
use std::{
    io::{self, Read},
    time::Duration,
};
use tokio::runtime::{Builder, Runtime};

/// For all of one request. A piece is a megabyte, so this is a very slow line.
const PATIENCE: Duration = Duration::from_secs(60);

/// What comes, piece by piece.
struct Body {
    runs: Runtime,
    reply: reqwest::Response,
    here: Vec<u8>,
    read: usize,
}

impl Read for Body {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        while self.read == self.here.len() {
            match self.runs.block_on(self.reply.chunk()).map_err(|e| io::Error::other(says(&e)))? {
                Some(next) => (self.here, self.read) = (next.into(), 0),
                None => return Ok(0),
            }
        }
        let n = to.len().min(self.here.len() - self.read);
        to[..n].copy_from_slice(&self.here[self.read..][..n]);
        self.read += n;
        Ok(n)
    }
}

/// The last reason says what is wrong, and the first one only that something is.
fn says(why: &reqwest::Error) -> String {
    let all = std::iter::successors(Some(why as &dyn std::error::Error), |it| it.source());
    all.last().map_or_else(String::new, ToString::to_string)
}

/// Asks for a file, or for `(first, last)` bytes of it.
pub fn get(url: &str, part: Option<(u64, u64)>) -> Result<Reply, String> {
    let runs = Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    // Where the files lie is another address, which the first one names.
    let web = nova_mcp::client::http(url)?.redirect(reqwest::redirect::Policy::limited(5));
    let web = web.https_only(!Places::is_try()).timeout(PATIENCE).user_agent("nova");
    let mut call = web.build().map_err(|e| says(&e))?.get(url);
    if let Some((first, last)) = part {
        call = call.header("range", format!("bytes={first}-{last}"));
    }
    let reply = runs.block_on(async { call.send().await }).map_err(|e| says(&e))?;
    match reply.status().as_u16() {
        status @ (200 | 206) => {
            Ok(Reply { part: status == 206, body: Box::new(Body { runs, reply, here: vec![], read: 0 }) })
        }
        status => Err(format!("the server replied {status}")),
    }
}
