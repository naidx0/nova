//! Asks a site of this computer what it shows.

use nova_model::files;
use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

/// Its name stands in the beginning, but some have half their program before it.
const HEAD: usize = 64 << 10;
/// Whoever listens takes a call at once, however busy it is: the system does that. On Windows nobody at all is only found out by
/// waiting.
const TAKES: Duration = Duration::from_millis(300);

/// Both addresses of this computer: a server may stand on one of them only.
fn doors(port: u16) -> [SocketAddr; 2] {
    [SocketAddr::from((Ipv4Addr::LOCALHOST, port)), SocketAddr::from((Ipv6Addr::LOCALHOST, port))]
}

/// Somebody listens there.
pub fn runs(port: u16) -> bool {
    doors(port).iter().any(|at| TcpStream::connect_timeout(at, TAKES).is_ok())
}

/// The title of the page at this address, empty when it has none. Nothing when no person can look at what is there: data,
/// a stream, a refusal, or nobody at all.
pub fn ask(url: &str, soon: Duration) -> Option<String> {
    asks(url, soon).ok()
}

/// Why no person can look at what is there.
enum Not {
    There,
    APage,
}

fn asks(url: &str, soon: Duration) -> Result<String, Not> {
    let port = files::door(url).ok_or(Not::APage)?;
    // What it says is locked, and only the engine of the browser reads it.
    if url.starts_with("https") {
        return runs(port).then(String::new).ok_or(Not::There);
    }
    let path = files::page(url).split('#').next().unwrap_or_default();
    let said = doors(port).into_iter().find_map(|at| hear(at, port, path, soon)).ok_or(Not::There)?;
    shown(&said).ok_or(Not::APage)
}

fn shown(said: &str) -> Option<String> {
    let (head, body) = said.split_once("\r\n\r\n")?;
    let code: u16 = head.strip_prefix("HTTP/1.")?.split(' ').nth(1)?.parse().ok()?;
    // Something that only refuses is an engine of some program.
    (shows(head) && code < 400).then(|| title(body).unwrap_or_default())
}

/// Of each of these servers the first of its pages that it shows, and the title of that. All are asked in the same moment: the end of
/// a turn waits for this, and no longer for many that say nothing than for one.
pub fn first_of_each<'a>(servers: &[Vec<&'a str>], soon: Duration) -> Vec<Option<(&'a str, String)>> {
    std::thread::scope(|all| {
        let asks: Vec<_> = servers.iter().map(|pages| all.spawn(move || first(pages, soon))).collect();
        asks.into_iter().map(|it| it.join().ok().flatten()).collect()
    })
}

/// One after the other: a server can have to build each page that somebody asks for.
fn first<'a>(pages: &[&'a str], soon: Duration) -> Option<(&'a str, String)> {
    let (ends, mut asked) = (Instant::now() + 2 * soon, HashSet::new());
    for url in pages {
        // Of two addresses that differ behind `#` alone it is asked once.
        if !asked.insert(url.split('#').next().unwrap_or(url)) {
            continue;
        }
        match asks(url, soon) {
            Ok(title) => return Some((url, title)),
            // Then none of them is, and one that is so slow is not asked for all.
            Err(Not::There) => break,
            Err(Not::APage) if Instant::now() > ends => break,
            Err(Not::APage) => {}
        }
    }
    None
}

fn shows(head: &str) -> bool {
    head.lines().any(|l| {
        let l = l.to_ascii_lowercase();
        l.starts_with("content-type:") && l.contains("text/html") || l.starts_with("location:")
    })
}

fn hear(at: SocketAddr, port: u16, path: &str, soon: Duration) -> Option<String> {
    let mut door = TcpStream::connect_timeout(&at, TAKES).ok()?;
    door.set_read_timeout(Some(soon)).ok()?;
    door.set_write_timeout(Some(soon)).ok()?;
    let line = if path.starts_with('/') { "" } else { "/" };
    let ask = format!(
        "GET {line}{path} HTTP/1.1\r\nHost: localhost:{port}\r\nAccept: text/html\r\nConnection: close\r\n\r\n"
    );
    door.write_all(ask.as_bytes()).ok()?;
    let (mut all, mut part) = (vec![], [0; 2048]);
    // Some pages come for as long as somebody reads them.
    let ends = Instant::now() + 2 * soon;
    while all.len() < HEAD
        && Instant::now() < ends
        && let Ok(n @ 1..) = door.read(&mut part)
    {
        all.extend_from_slice(&part[..n]);
        let said = String::from_utf8_lossy(&all);
        // A stream never ends, and its head says already that it is no page.
        let data = said.split_once("\r\n\r\n").is_some_and(|it| !shows(it.0));
        if !all.starts_with(b"HTTP/") || data || title(&said).is_some() {
            break;
        }
    }
    Some(String::from_utf8_lossy(&all).into_owned())
}

fn title(page: &str) -> Option<String> {
    let low = page.to_ascii_lowercase();
    // One that only stands in a program or a remark of the page is not its name.
    let mut from = 0;
    let from = loop {
        from += low[from..].find('<')?;
        let ends = [("<script", "</script"), ("<style", "</style"), ("<!--", "-->")];
        match ends.iter().find(|(begins, _)| low[from..].starts_with(begins)) {
            Some((_, ends)) => from += low[from..].find(ends)?,
            None if low[from..].starts_with("<title") => break from + low[from..].find('>')? + 1,
            None => from += 1,
        }
    };
    let words = &page[from..from + low[from..].find("</title>")?];
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = words.replace("&amp;", "&").replace("&#39;", "'").replace("&quot;", "\"");
    (!words.is_empty()).then(|| words.chars().take(80).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::time::Instant;

    /// Some pages come for as long as somebody reads them. The end of a turn waits for what this says.
    #[test]
    fn a_page_that_never_ends_is_read_only_for_a_moment() {
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let url = format!("http://localhost:{}/", door.local_addr().unwrap().port());
        std::thread::spawn(move || {
            let mut line = door.accept().unwrap().0;
            _ = line.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n");
            let ends = Instant::now() + Duration::from_secs(8);
            while Instant::now() < ends && line.write_all(b"<p>").is_ok() {
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        let begins = Instant::now();
        assert_eq!(ask(&url, Duration::from_millis(300)).as_deref(), Some(""), "it is a page, and has no name yet");
        assert!(begins.elapsed() < Duration::from_secs(4), "{:?}", begins.elapsed());
    }
}
