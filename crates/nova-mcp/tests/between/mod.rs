//! A mail server that is odd in one way, for tests here and in `nova-host`.

use nova_mcp::pretend_post::PostOffice;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    thread,
};

/// How the server behaves on a line that listens, or on one more line.
#[derive(Clone, Copy)]
pub enum Odd {
    /// It takes the word `IDLE` and hangs up.
    HangsUp,
    /// It takes it, and says at once how many letters there are, each time.
    SaysAtOnce,
    /// It takes so many lines at the same time and refuses one more, as many do that count them.
    Lines(usize),
}

/// Stands between the program and the pretended mail server.
pub struct Between {
    pub at: String,
    pub logins: Arc<AtomicUsize>,
    pub idles: Arc<AtomicUsize>,
}

impl Between {
    pub fn open(post: &PostOffice, odd: Odd) -> Self {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = door.local_addr().unwrap().to_string();
        let (logins, idles, to) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)), post.imap.clone());
        let (l, i, open) = (logins.clone(), idles.clone(), Arc::new(AtomicUsize::new(0)));
        thread::spawn(move || {
            for near in door.incoming().flatten() {
                let (to, l, i, open) = (to.clone(), l.clone(), i.clone(), open.clone());
                thread::spawn(move || {
                    let many = open.fetch_add(1, SeqCst);
                    _ = carries(near, &to, odd, many, &l, &i);
                    open.fetch_sub(1, SeqCst);
                });
            }
        });
        Self { at, logins, idles }
    }
}

fn carries(
    near: TcpStream,
    to: &str,
    odd: Odd,
    many: usize,
    logins: &AtomicUsize,
    idles: &AtomicUsize,
) -> std::io::Result<()> {
    let far = TcpStream::connect(to)?;
    let near_too = Arc::new(Mutex::new(near.try_clone()?));
    let (mut from_far, back) = (far.try_clone()?, near_too.clone());
    thread::spawn(move || {
        let mut some = [0; 8_192];
        while let Ok(n @ 1..) = from_far.read(&mut some) {
            if back.lock().unwrap().write_all(&some[..n]).is_err() {
                break;
            }
        }
        _ = back.lock().unwrap().shutdown(std::net::Shutdown::Both);
    });
    let (mut lines, mut far) = (BufReader::new(near), far);
    let mut line = String::new();
    while lines.read_line(&mut line)? > 0 {
        let tag = line.split(' ').next().unwrap_or_default().to_owned();
        if line.contains(" LOGIN ") {
            logins.fetch_add(1, SeqCst);
            if matches!(odd, Odd::Lines(most) if many >= most) {
                let no = format!("{tag} NO [ALERT] Too many simultaneous connections.\r\n");
                near_too.lock().unwrap().write_all(no.as_bytes())?;
                line.clear();
                continue;
            }
        }
        if line.trim_end().ends_with(" IDLE") {
            idles.fetch_add(1, SeqCst);
            match odd {
                Odd::HangsUp => return far.shutdown(std::net::Shutdown::Both),
                Odd::SaysAtOnce => {
                    near_too.lock().unwrap().write_all(b"+ idling\r\n* 1 EXISTS\r\n")?;
                    line.clear();
                    // `DONE`
                    lines.read_line(&mut line)?;
                    near_too.lock().unwrap().write_all(format!("{tag} OK done\r\n").as_bytes())?;
                    line.clear();
                    continue;
                }
                Odd::Lines(_) => {}
            }
        }
        far.write_all(line.as_bytes())?;
        line.clear();
    }
    far.shutdown(std::net::Shutdown::Both)
}
