//! What runs on this computer and shows a page: every door that listens here and answers with one.

use std::collections::HashMap;
use std::time::Duration;

use nova_host::site;

/// One that answers later than this is not for people.
const SOON: Duration = Duration::from_millis(400);

/// A door, and the number of the program behind it.
type Door = (u16, u32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Served {
    pub port: u16,
    pub name: String,
}

impl Served {
    pub fn address(&self) -> String {
        format!("http://localhost:{}/", self.port)
    }
}

/// Each door is asked once and not again as long as the same program holds it.
#[derive(Clone, Default)]
pub struct Asked {
    /// In which look it was there first, and what it said.
    doors: HashMap<Door, (u32, Option<Served>)>,
    looks: u32,
}

impl Asked {
    /// Takes a moment: not on the window's thread.
    pub fn look(mut self) -> Self {
        let mut doors = doors();
        // What Nova has open itself is for no person.
        doors.retain(|(port, by)| wanted(*port) && (cfg!(test) || *by != std::process::id()));
        doors.sort_unstable();
        doors.dedup();
        self.doors.retain(|door, _| doors.contains(door));
        let new: Vec<_> = doors.into_iter().filter(|door| !self.doors.contains_key(door)).collect();
        let asked: Vec<_> = std::thread::scope(|all| {
            let each: Vec<_> = new.into_iter().map(|door| (door, all.spawn(move || ask(door.0)))).collect();
            each.into_iter().map(|(door, it)| (door, it.join().ok().flatten())).collect()
        });
        self.looks += 1;
        self.doors.extend(asked.into_iter().map(|(door, it)| (door, (self.looks, it))));
        self
    }

    #[cfg(test)]
    pub fn with(port: u16, name: &str) -> Self {
        Self { doors: [((port, 1), (1, Some(Served { port, name: name.into() })))].into(), looks: 1 }
    }

    pub fn all(&self) -> Vec<&Served> {
        let mut all: Vec<_> =
            self.doors.iter().filter_map(|((_, by), (look, it))| Some((look, by, it.as_ref()?))).collect();
        // The newest first. Of those that were there before the first look, the program with the highest number.
        all.sort_by(|(look, by, it), (other, than, that)| (other, than, it.port).cmp(&(look, by, that.port)));
        let mut seen = std::collections::HashSet::new();
        all.into_iter().map(|(_, _, it)| it).filter(|it| seen.insert(it.port)).collect()
    }
}

/// Its page, if it has one.
fn ask(port: u16) -> Option<Served> {
    site::ask(&format!("http://localhost:{port}/"), SOON).map(|name| Served { port, name })
}

/// Below are doors of the system itself, but for the two of the web.
fn wanted(port: u16) -> bool {
    port >= 1024 || matches!(port, 80 | 443)
}

#[cfg(windows)]
fn doors() -> Vec<Door> {
    use windows::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, TCP_TABLE_OWNER_PID_LISTENER};
    use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
    let table = |family: u32| -> Vec<u32> {
        let mut size = 0;
        // SAFETY: it says how much room it needs, and then gets that much. Whole numbers of four bytes, as in the table.
        unsafe {
            GetExtendedTcpTable(None, &mut size, false, family, TCP_TABLE_OWNER_PID_LISTENER, 0);
            let mut room = vec![0u32; size as usize / 4 + 64];
            size = room.len() as u32 * 4;
            let to = Some(room.as_mut_ptr().cast());
            match GetExtendedTcpTable(to, &mut size, false, family, TCP_TABLE_OWNER_PID_LISTENER, 0) {
                0 => room,
                _ => vec![],
            }
        }
    };
    // First how many rows there are. Each is so many whole numbers, with the port at one place and the program at the end.
    let rows = |family: u32, wide: usize, port: usize| {
        let all = table(family);
        let many = all.first().map_or(0, |n| *n as usize);
        let rows = all.get(1..).unwrap_or_default().chunks_exact(wide).take(many);
        rows.map(|row| (u16::from_be(row[port] as u16), row[wide - 1])).collect::<Vec<_>>()
    };
    [rows(AF_INET.0.into(), 6, 2), rows(AF_INET6.0.into(), 14, 5)].concat()
}

#[cfg(unix)]
fn doors() -> Vec<Door> {
    let ask = ["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpn"];
    let Ok(said) = nova_first::output(std::process::Command::new("lsof").args(ask)) else { return vec![] };
    let (mut all, mut program) = (vec![], 0);
    for line in String::from_utf8_lossy(&said.stdout).lines() {
        match line.split_at_checked(1) {
            Some(("p", id)) => program = id.parse().unwrap_or(0),
            Some(("n", at)) => {
                all.extend(at.rsplit(':').next().and_then(|p| p.parse().ok()).map(|port| (port, program)))
            }
            _ => {}
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    fn serve(says: &'static str) -> (u16, Arc<AtomicUsize>) {
        serve_at("127.0.0.1:0", says)
    }

    fn serve_at(at: &str, says: &'static str) -> (u16, Arc<AtomicUsize>) {
        let (door, asked) = (TcpListener::bind(at).unwrap(), Arc::new(AtomicUsize::new(0)));
        let (port, count) = (door.local_addr().unwrap().port(), asked.clone());
        std::thread::spawn(move || {
            for mut one in door.incoming().flatten() {
                count.fetch_add(1, SeqCst);
                let _ = one.read(&mut [0; 1024]);
                let _ = one.write_all(says.as_bytes());
            }
        });
        (port, asked)
    }

    #[test]
    fn what_shows_a_page_here_is_found_with_its_name_and_asked_once() {
        let (shop, asked) =
            serve("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<TITLE>The\n shop &amp; more</title>");
        let (data, _) = serve("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{}");
        let (other, _) = serve("SSH-2.0-something\r\n\r\n");
        let (closed, _) = serve("HTTP/1.1 404 Not Found\r\nContent-Type: text/html\r\n\r\n<title>No</title>");
        let (six, _) = serve_at("[::1]:0", "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<title>Six</title>");
        let all = Asked::default().look();
        let name = |port| all.all().into_iter().find(|it| it.port == port).map(|it| it.name.clone());
        assert_eq!(name(shop).as_deref(), Some("The shop & more"));
        assert_eq!(name(six).as_deref(), Some("Six"), "it stands on the newer address only");
        assert_eq!([name(data), name(other), name(closed)], [None, None, None]);
        // The Nova that somebody has open on this computer asks each new server too, in the same words, but once. Who asks
        // with each look has asked five times more.
        let once = asked.load(SeqCst);
        (0..5).fold(all, |it, _| it.look());
        assert!((once..once + 5).contains(&asked.load(SeqCst)), "{once}, and then {}", asked.load(SeqCst));

        // A name that stands far down, and the newest first. Here, because a second test would ask the doors of this one.
        let late = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<script>// <title>Not this</title> {}</script><!-- <title>Nor this</title> --><title>Late</title>",
            "x".repeat(30 << 10)
        );
        let (first, _) = serve(late.leak());
        let all = Asked::default().look();
        let (second, _) = serve("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<title>New</title>");
        let all = all.look();
        let mine: Vec<_> =
            all.all().into_iter().filter(|it| [first, second].contains(&it.port)).map(|it| it.name.as_str()).collect();
        assert_eq!(mine, ["New", "Late"]);
    }
}
