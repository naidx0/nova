//! The two requests that `update` makes. Rune's own way to the web: the system's encryption and its list of who can be
//! trusted, so that no second one of either has to be in the program.

use crate::{Places, Reply};
use rune_update::transport::{HttpRequest, Transport, UreqTransport};
use std::{cell::OnceCell, time::Duration};

/// For all of one request. A large piece is made for about five seconds, so this is a line that became much slower. For a small
/// one, a megabyte, it is a very slow line.
const PATIENCE: Duration = Duration::from_secs(60);

/// Asks for a file, or for `(first, last)` bytes of it.
pub fn get(url: &str, part: Option<(u64, u64)>) -> Result<Reply, String> {
    thread_local!(static WEB: OnceCell<UreqTransport> = const { OnceCell::new() });
    let mut headers = vec![("user-agent".to_owned(), "nova".to_owned())];
    headers.extend(part.map(|(first, last)| ("range".to_owned(), format!("bytes={first}-{last}"))));
    let (status, body) = if Places::is_try() && url.starts_with("http://127.0.0.1:") {
        let mut request = rune_http::Request::get(url).timeout(PATIENCE);
        request.headers = headers;
        let (status, _, body) = rune_http::Client::new().send(&request).map_err(|e| e.to_string())?.into_parts();
        (status, Box::new(body) as Box<dyn std::io::Read>)
    } else {
        let request = HttpRequest { url: url.into(), headers, timeout: Some(PATIENCE) };
        let web = |web: &OnceCell<UreqTransport>| web.get_or_init(UreqTransport::new).get(&request);
        let reply = WEB.with(web).map_err(|e| e.to_string())?;
        (reply.status, reply.body as Box<dyn std::io::Read>)
    };
    match status {
        200 | 206 => Ok(Reply { part: status == 206, body }),
        _ => Err(format!("the server says {status}")),
    }
}
