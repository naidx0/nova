//! `nova mcp mailbox <address> <imap> <smtp>`: the mailbox of a person as a server like any other, so that nothing else has
//! to be put on the computer for it. The password for apps is in `PASSWORD`, from the key store of the system.
//!
//! It looks with `EXAMINE` and `BODY.PEEK`, so to look marks nothing. One thing is ever changed: letters that the person
//! cleared from Nova's inbox are marked as read, and as unread again when they take that back (`marks`). Nothing is moved,
//! named otherwise or deleted. What an agent can see answers only the one who wrote, and `goes` sends what the person wrote. Everything but a computer's own address is spoken to through TLS only.

use crate::{KNOWN, LINE, NEWEST, PROTOCOL, came, tell};
use base64::{Engine, engine::general_purpose::STANDARD};
use mail_parser::{DateTime, Message, MessageParser};
use nova_model::wrote::{Begins, address_of, whom};
use rustls::{ClientConfig, ClientConnection, StreamOwned, pki_types::ServerName};
use rustls_platform_verifier::BuilderVerifierExt;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    io::{self, BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream, ToSocketAddrs},
    process::ExitCode,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

mod goes;
mod parts;
pub use goes::{FILES, HEADS, SENDS};

/// The word before the address, in place of a folder.
pub const MAILBOX: &str = "mailbox";
pub use nova_model::servers::{MAIL_ADDRESS as ADDRESS, MAIL_PASSWORD as PASSWORD, is_address};
/// The newest of what is not read yet, and how much of each is fetched for a list and for reading it.
const MOST: usize = 20;
/// So many at most when somebody looks for some, and so many when they do not say.
const FOUND: u64 = 50;
const SOME: u64 = 10;
/// Among so many the newest are looked for.
const LOOKED: usize = 2_000;
const PART: usize = 32 << 10;
const WHOLE: usize = 1 << 20;
const FIRST: usize = 240;
/// So much of all of them together, when they are few: then nobody has to read them one by one.
const TOGETHER: usize = 4_000;
/// A line or a piece that is longer is no answer of a mail server.
const TOO_LONG: usize = 4 << 20;
const PATIENCE: Duration = Duration::from_secs(20);
/// Nova itself marks letters as read with this, or as unread again. No list of tools has it either.
pub const MARKS: &str = "mark_mail";
/// Nova itself brings letters into its inbox with this. No list of tools has it, so no agent finds it.
pub const BRINGS: &str = "bring_mail";
/// Nova itself asks with this where a letter is on the web, and with that brings all of its conversation.
pub const PLACE: &str = "place_mail";
pub const WHOLE_TALK: &str = "bring_talk";
/// Nova itself asks with this to be told when something comes or changes, and then hears `CHANGED` by itself.
pub const HEARS: &str = "hear_mail";
pub const CHANGED: &str = "notifications/mail";
/// Nova itself asks with these what is attached to a letter, and takes one file of it.
pub const NAMES_FILES: &str = "name_files";
pub const TAKES_FILE: &str = "take_file";
/// After so many times `PATIENCE` without a word it looks itself: not every server says what was read elsewhere.
const LOOKS: usize = 3;
/// So long it leaves a server alone when the line that listens ended, and twice as long each time, up to `LONGEST`. Whoever
/// signs in again and again is shut out.
const RESTS: Duration = Duration::from_secs(30);
const LONGEST: Duration = Duration::from_secs(15 * 60);
/// So long it waits when the server said something and nothing was new, and twice as long each time, up to `QUIET`.
const NOTHING_NEW: Duration = Duration::from_secs(1);
/// A line that says nothing is asked as often. One that lasted so long held.
const QUIET: Duration = Duration::from_secs(20 * LOOKS as u64);
/// So many letters of one conversation, by so many of those that are known, and so many looks for those that answer what
/// was found.
const TALK: usize = 100;
const BY: usize = 8;
const ROUNDS: usize = 5;
/// So many letters at once, and so far back the first time.
const PACK: usize = 50;
const DAYS: i64 = 90;
/// So many of those to whom one letter went.
const TOS: usize = 20;

trait Both: Read + Write {}
impl<T: Read + Write> Both for T {}
type Wire = BufReader<Box<dyn Both>>;

/// Why it did not work. `Lost`: the connection went, so nobody knows how far it came.
#[derive(Clone, Debug)]
enum Fault {
    No(String),
    Lost(String),
}

impl From<io::Error> for Fault {
    fn from(why: io::Error) -> Self {
        Self::Lost(match why.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => "No response for 20 seconds.".into(),
            _ => "The connection was lost.".into(),
        })
    }
}

impl Fault {
    fn words(self) -> String {
        let (Self::No(words) | Self::Lost(words)) = self;
        words
    }
}

type Came<T> = Result<T, Fault>;

const NOT_TAKEN: &str = "Wrong email address or password.";
const NOT_AT_GOOGLE: &str =
    "Google didn't accept this password. Create a new one while signed in with this same address.";

const FULL: &str = "The mail server isn't accepting sign-ins right now.";

/// Whether a server that says no to a sign-in means something else than the name or the password: too many lines, or that it
/// cannot do it now. In doubt it is the password, for that is not said again and again.
fn is_full(said: &str) -> bool {
    let has = |words: &[&str]| words.iter().any(|it| said.contains(it));
    !has(&["[AUTHENTICATIONFAILED]", "[AUTHORIZATIONFAILED]", "[EXPIRED]"])
        && has(&[
            "[UNAVAILABLE]",
            "[LIMIT]",
            "[INUSE]",
            "[SERVERBUG]",
            "TOO MANY",
            "SIMULTANEOUS",
            "CONNECTIONS",
            "TRY AGAIN",
            "TRY LATER",
            "TEMPORAR",
            "NOT CONNECTED",
        ])
}

/// Whether this is said of a password that was not taken. With the same one it is said again.
pub fn is_not_taken(why: &str) -> bool {
    [NOT_TAKEN, NOT_AT_GOOGLE].contains(&why)
}

fn no<T>(words: impl Into<String>) -> Came<T> {
    Err(Fault::No(words.into()))
}

/// What was unread at the last look: the era of the inbox, and each letter by its number.
type Had = Rc<RefCell<(String, BTreeMap<u32, Vec<u8>>)>>;

struct Mailbox {
    address: String,
    imap: String,
    smtp: String,
    password: String,
    open: Option<Imap>,
    /// It stays when the connection goes.
    had: Had,
    /// Whoever listens has the number that stands here. Even: nobody does.
    listens: Arc<AtomicU64>,
}

fn host(of: &str) -> &str {
    of.rsplit_once(':').map_or(of, |(host, _)| host)
}

/// This computer itself, where a helper for mail can listen without TLS.
pub(crate) fn own(host: &str) -> bool {
    let host = host.trim_matches(['[', ']']);
    host == "localhost" || host.parse().is_ok_and(|ip: std::net::IpAddr| ip.is_loopback())
}

/// Only the socket is retried. No login or mail command has been sent yet.
fn connect_to<T, I: Iterator<Item = SocketAddr>>(
    to: &str,
    mut resolve: impl FnMut() -> io::Result<I>,
    mut connect: impl FnMut(&SocketAddr, Duration) -> io::Result<T>,
) -> Came<T> {
    use io::ErrorKind as Kind;
    let missing = || Fault::No(format!("Couldn't find {to}. Check your network and try again."));
    let lookup = Instant::now();
    let found = resolve().or_else(|why| {
        let transient = matches!(why.kind(), Kind::Interrupted | Kind::TimedOut | Kind::WouldBlock);
        // Winsock reports WSATRY_AGAIN without an io::ErrorKind for it.
        #[cfg(windows)]
        let transient = transient || why.raw_os_error() == Some(11002);
        if !transient || lookup.elapsed() >= PATIENCE / 2 {
            return Err(why);
        }
        std::thread::sleep(Duration::from_millis(100));
        resolve()
    });
    let mut addresses: Vec<_> = found.map_err(|_| missing())?.collect();
    let first = addresses.first().ok_or_else(missing)?;
    // A broken route can leave several IPv6 addresses silent while IPv4 works, or the other way around.
    let other = addresses.iter().position(|at| at.is_ipv4() != first.is_ipv4());
    if let Some(index) = other {
        addresses[1..=index].rotate_right(1);
    }
    // The resolver has its own timeouts. Even a slow successful lookup deserves a connection attempt.
    let began = Instant::now();
    let rank = |why| match why {
        Kind::PermissionDenied => 4,
        Kind::ConnectionRefused => 3,
        Kind::TimedOut | Kind::WouldBlock => 2,
        Kind::NetworkUnreachable | Kind::HostUnreachable => 1,
        _ => 0,
    };
    let mut failure = Kind::Other;
    let mut retry_first = false;
    for i in 0..=addresses.len() {
        let retry = i == addresses.len();
        if retry && !retry_first {
            break;
        }
        let at = if retry { &addresses[0] } else { &addresses[i] };
        let left = PATIENCE.saturating_sub(began.elapsed());
        // Split the available time between untried addresses. Reserve a second chance for a slow first route.
        let probe = i == 0 && other.is_some();
        let wait = if retry {
            left.min(PATIENCE / 2)
        } else if probe {
            left.min(Duration::from_secs(2))
        } else {
            let available = if retry_first { left.saturating_sub(PATIENCE / 2) } else { left };
            let routes = u32::try_from(addresses.len() - i).unwrap_or(u32::MAX);
            (available / routes).min(PATIENCE / 2)
        };
        if wait.is_zero() {
            continue;
        }
        let why = match connect(at, wait) {
            Ok(wire) => return Ok(wire),
            Err(why) => why.kind(),
        };
        if rank(why) >= rank(failure) {
            failure = why;
        }
        if probe && matches!(why, Kind::TimedOut | Kind::WouldBlock) {
            retry_first = true;
        }
    }
    let words = match failure {
        Kind::PermissionDenied => format!("The connection to {to} was blocked. Check your network settings."),
        Kind::ConnectionRefused => format!("{to} refused the connection. Try again later."),
        Kind::TimedOut | Kind::WouldBlock => {
            format!("The connection to {to} timed out. Check your network and try again.")
        }
        Kind::NetworkUnreachable | Kind::HostUnreachable => {
            format!("No route to {to}. Check your network and try again.")
        }
        _ => format!("{to} isn't responding. Check your network and try again."),
    };
    no(words)
}

fn dial(to: &str) -> Came<TcpStream> {
    let wire = connect_to(to, || to.to_socket_addrs(), TcpStream::connect_timeout)?;
    wire.set_read_timeout(Some(PATIENCE))?;
    wire.set_write_timeout(Some(PATIENCE))?;
    Ok(wire)
}

fn sealed(wire: TcpStream, host: &str) -> Came<Box<dyn Both>> {
    let wrong = |_| Fault::No(format!("Couldn't connect to {host} securely."));
    #[allow(deprecated, reason = "the same one as for addresses")]
    let ring = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(ring).with_safe_default_protocol_versions().map_err(wrong)?;
    let config = config.with_platform_verifier().map_err(wrong)?.with_no_client_auth();
    let name =
        ServerName::try_from(host.to_owned()).map_err(|_| Fault::No(format!("{host} isn't a valid server name.")))?;
    let mut wire = StreamOwned::new(ClientConnection::new(Arc::new(config), name).map_err(wrong)?, wire);
    // Now, and not with the first word: who is not the one we want is told nothing.
    while wire.conn.is_handshaking() {
        wire.conn
            .complete_io(&mut wire.sock)
            .map_err(|_| Fault::No(format!("Couldn't verify the identity of {host}.")))?;
    }
    Ok(Box::new(wire))
}

fn line(wire: &mut Wire) -> Came<Vec<u8>> {
    let mut line = vec![];
    wire.by_ref().take(TOO_LONG as u64).read_until(b'\n', &mut line)?;
    if line.last() != Some(&b'\n') {
        return Err(Fault::Lost("The connection was lost.".into()));
    }
    line.truncate(line.trim_ascii_end().len());
    Ok(line)
}

/// One answer: its words, and the pieces that came whole.
#[derive(Default)]
struct Said {
    words: String,
    pieces: Vec<Vec<u8>>,
}

struct Imap {
    wire: Wire,
    count: u32,
    /// It is Gmail, which says more of a letter. Nothing: nobody has asked it.
    gmail: Option<bool>,
    had: Had,
}

impl Imap {
    fn open(of: &Mailbox) -> Came<Self> {
        let (name, wire) = (host(&of.imap), dial(&of.imap)?);
        let wire = if own(name) { Box::new(wire) } else { sealed(wire, name)? };
        let mut me = Self { wire: BufReader::new(wire), count: 0, gmail: None, had: of.had.clone() };
        line(&mut me.wire)?;
        let quoted = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
        let tag = me.begin(&format!("LOGIN {} {}", quoted(&of.address), quoted(&of.password)))?;
        loop {
            let said = me.said()?.words;
            let Some(said) = said.strip_prefix(&tag) else { continue };
            let said = said.trim_start().to_uppercase();
            if said.starts_with("OK") {
                return Ok(me);
            }
            // What the server says about it can hold the address, and helps nobody.
            return no(if is_full(&said) {
                FULL
            } else if of.imap.contains(".gmail.") {
                NOT_AT_GOOGLE
            } else {
                NOT_TAKEN
            });
        }
    }

    fn said(&mut self) -> Came<Said> {
        let mut said = Said::default();
        loop {
            let line = line(&mut self.wire)?;
            let words = String::from_utf8_lossy(&line);
            said.words += &words;
            // `{12}` at the end: twelve bytes follow, and then the line goes on.
            let long = words.strip_suffix('}').and_then(|it| it.rsplit_once('{')).and_then(|(_, n)| n.parse().ok());
            let Some(long) = long.filter(|long: &usize| *long <= goes::LARGE) else { return Ok(said) };
            let mut piece = vec![0; long];
            self.wire.read_exact(&mut piece)?;
            said.pieces.push(piece);
        }
    }

    fn begin(&mut self, what: &str) -> Came<String> {
        self.count += 1;
        let tag = format!("n{}", self.count);
        write!(self.wire.get_mut(), "{tag} {what}\r\n")?;
        self.wire.get_mut().flush()?;
        Ok(tag)
    }

    fn end(&mut self, tag: &str) -> Came<Vec<Said>> {
        let mut all = vec![];
        loop {
            let said = self.said()?;
            match said.words.strip_prefix(tag) {
                Some(rest) if rest.trim_start().to_uppercase().starts_with("OK") => return Ok(all),
                Some(_) => return no("The mail server refused the request."),
                None => all.push(said),
            }
        }
    }

    fn ask(&mut self, what: &str) -> Came<Vec<Said>> {
        let tag = self.begin(what)?;
        self.end(&tag)
    }

    /// The inbox, only to look at it. A number of a letter means the same only while this one stays.
    fn inbox(&mut self) -> Came<String> {
        Ok(era(&self.ask("EXAMINE INBOX")?))
    }

    /// The inbox, or where that lies which the person sent. Only to look at it. Nothing when nobody says where that is.
    fn folder(&mut self, sent: bool) -> Came<Option<String>> {
        if !sent {
            return self.inbox().map(Some);
        }
        let Some(name) = self.sent()? else { return Ok(None) };
        let all = self.ask(&format!("EXAMINE \"{name}\""))?;
        Ok(Some(era(&all)))
    }

    fn sent(&mut self) -> Came<Option<String>> {
        self.called("\\sent")
    }

    /// The folder that the server says is for this.
    fn called(&mut self, what: &str) -> Came<Option<String>> {
        let all = self.ask("LIST \"\" \"*\"")?;
        let is = |said: &&Said| {
            let marks = said.words.split(')').next().unwrap_or_default().to_lowercase();
            marks.split([' ', '(']).any(|it| it == what)
        };
        let name = all.iter().find(is).and_then(|said| {
            let words = said.words.trim_end();
            if words.ends_with('"') { words.rsplit('"').nth(1) } else { words.rsplit(' ').next() }
        });
        Ok(name.map(str::to_owned))
    }

    fn is_gmail(&mut self) -> Came<bool> {
        if let Some(is) = self.gmail {
            return Ok(is);
        }
        let is = self.can("X-GM-EXT-1")?;
        self.gmail = Some(is);
        Ok(is)
    }

    /// Whether the server says that it knows this word.
    fn can(&mut self, word: &str) -> Came<bool> {
        match self.ask("CAPABILITY") {
            Ok(all) => Ok(all.iter().any(|it| it.words.to_uppercase().split_whitespace().any(|it| it == word))),
            // One that does not know the question knows none.
            Err(Fault::No(_)) => Ok(false),
            Err(lost) => Err(lost),
        }
    }

    /// Waits until the server says that something is new or otherwise in the inbox, or for a while. Whether it said so.
    fn idles(&mut self, goes_on: &dyn Fn() -> bool) -> Came<bool> {
        let tag = self.begin("IDLE")?;
        if !self.said()?.words.starts_with('+') {
            return no("The mail server isn't responding.");
        }
        let (mut line, mut said) = (vec![], false);
        for _ in 0..LOOKS {
            match self.wire.by_ref().take(TOO_LONG as u64).read_until(b'\n', &mut line) {
                Ok(0) => return Err(Fault::Lost("The connection was lost.".into())),
                // `* OK Still here` is no news.
                Ok(_) if !line.starts_with(b"* OK") => {
                    said = true;
                    break;
                }
                Ok(_) => line.clear(),
                Err(why) if matches!(why.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
                Err(why) => return Err(why.into()),
            }
            if !goes_on() {
                break;
            }
        }
        write!(self.wire.get_mut(), "DONE\r\n")?;
        self.wire.get_mut().flush()?;
        self.end(&tag).map(|_| said)
    }

    /// The numbers of those that this finds, the oldest first.
    fn search(&mut self, what: &str) -> Came<Vec<u32>> {
        let found = self.ask(&format!("UID SEARCH {what}"))?;
        Ok(Self::numbers(&found))
    }

    /// The same with words of somebody else in it. In no way can these say anything but what is looked for.
    fn search_for(&mut self, what: &[(&str, String)]) -> Came<Vec<u32>> {
        let plain = what.iter().all(|(_, words)| words.is_ascii());
        let mut line = if plain { "UID SEARCH ALL".to_owned() } else { "UID SEARCH CHARSET UTF-8 ALL".to_owned() };
        let mut tag = None;
        for (name, words) in what {
            let words = flat(words);
            line += &format!(" {name}");
            if words.is_empty() {
                continue;
            }
            if words.is_ascii() {
                line += &format!(" \"{}\"", words.replace('\\', "\\\\").replace('"', "\\\""));
                continue;
            }
            // Other letters go by themselves, once the server has said that it waits for them.
            line += &format!(" {{{}}}", words.len());
            match &tag {
                None => tag = Some(self.begin(&line)?),
                Some(_) => write!(self.wire.get_mut(), "{line}\r\n")?,
            }
            self.wire.get_mut().flush()?;
            if !self.said()?.words.starts_with('+') {
                return no("This mail server looks only for plain letters.");
            }
            line = words;
        }
        let tag = match tag {
            None => self.begin(&line)?,
            Some(tag) => {
                write!(self.wire.get_mut(), "{line}\r\n")?;
                self.wire.get_mut().flush()?;
                tag
            }
        };
        let found = self.end(&tag)?;
        Ok(Self::numbers(&found))
    }

    fn numbers(found: &[Said]) -> Vec<u32> {
        let numbers = found.iter().filter_map(|said| said.words.strip_prefix("* SEARCH"));
        let mut all: Vec<u32> = numbers.flat_map(str::split_whitespace).filter_map(|n| n.parse().ok()).collect();
        all.sort_unstable();
        all
    }

    /// Of these so many that came last.
    fn newest(&mut self, all: &[u32], most: usize) -> Came<Vec<u32>> {
        let which = all.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        let said = self.ask(&format!("UID FETCH {which} (UID INTERNALDATE)"))?;
        let one = |said: &Said| {
            let number = said.words.split_once("UID ")?.1.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
            let at = said.words.split_once("INTERNALDATE \"")?.1.split('"').next()?.trim();
            let at = format!("Date: {}\n\n", at.replacen('-', " ", 2));
            let at = read(at.as_bytes())?.date()?.to_timestamp();
            Some((at, number))
        };
        let mut came: Vec<(i64, u32)> = said.iter().filter_map(one).collect();
        came.sort_unstable();
        Ok(came.into_iter().rev().take(most).map(|it| it.1).collect())
    }

    fn letters(&mut self, which: &str, most: usize) -> Came<Vec<(u32, Vec<u8>)>> {
        self.pieces(which, &format!("BODY.PEEK[]<0.{most}>"))
    }

    fn pieces(&mut self, which: &str, what: &str) -> Came<Vec<(u32, Vec<u8>)>> {
        let all = self.ask(&format!("UID FETCH {which} (UID {what})"))?;
        let one = |mut said: Said| {
            let number = said.words.split_once("UID ")?.1;
            let number = number.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?;
            Some((number, said.pieces.pop()?))
        };
        Ok(all.into_iter().filter_map(one).collect())
    }

    /// What each of these is called, and the letters that it names as those before it.
    fn names(&mut self, all: &[u32]) -> Came<Vec<(u32, String, Vec<String>)>> {
        if all.is_empty() {
            return Ok(vec![]);
        }
        let all = self.pieces(&numbered(all), "BODY.PEEK[HEADER.FIELDS (MESSAGE-ID REFERENCES IN-REPLY-TO)]")?;
        let name = |(n, head): (u32, Vec<u8>)| {
            let it = read(&head)?;
            let before = [it.references(), it.in_reply_to()].into_iter().flatten().flat_map(|all| all.iter());
            Some((n, it.message_id().map(flat)?, before.map(flat).collect()))
        };
        Ok(all.into_iter().filter_map(name).collect())
    }

    /// The number that Gmail has for the conversation of each.
    fn threads(&mut self, all: &[u32]) -> Came<BTreeMap<u32, u64>> {
        Ok(threads(&self.ask(&format!("UID FETCH {} (UID X-GM-THRID)", numbered(all)))?))
    }

    /// The conversation of the first of these letters that is there, wherever it lies.
    fn thread_of(&mut self, ids: &[String]) -> Came<Option<u64>> {
        let Some(all) = self.called("\\all")? else { return Ok(None) };
        for id in ids.iter().take(BY) {
            let found = match id.split_once('-').and_then(|(era, n)| Some((era, n.parse::<u32>().ok()?))) {
                // One without a name of its own is known by its place in the inbox.
                Some((then, n)) if self.inbox()? == then => vec![n],
                Some(_) => vec![],
                None => {
                    self.ask(&format!("EXAMINE \"{all}\""))?;
                    self.search_for(&[("HEADER Message-ID", format!("<{id}>"))])?
                }
            };
            if !found.is_empty()
                && let Some((_, thread)) = self.threads(&found)?.pop_first()
            {
                return Ok(Some(thread));
            }
        }
        Ok(None)
    }

    /// Puts what was sent where the person looks for it. Some do that by themselves.
    fn keep(&mut self, letter: &str) -> Came<()> {
        let Some(name) = self.sent()? else { return Ok(()) };
        let tag = self.begin(&format!("APPEND \"{name}\" (\\Seen) {{{}}}", letter.len()))?;
        if !self.said()?.words.starts_with('+') {
            return no("The mail server didn't accept it.");
        }
        write!(self.wire.get_mut(), "{letter}\r\n")?;
        self.wire.get_mut().flush()?;
        self.end(&tag).map(|_| ())
    }
}

/// The highest numbers came last.
fn newest_of(mut all: Vec<u32>, most: usize) -> Vec<u32> {
    all.sort_unstable();
    all.split_off(all.len().saturating_sub(most))
}

/// The numbers of the letters of which this is said.
fn having(all: &[Said], what: &str) -> Vec<u32> {
    let one = |said: &Said| {
        let number = said.words.split_once("UID ")?.1;
        number.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
    };
    all.iter().filter(|said| said.words.to_lowercase().contains(what)).filter_map(one).collect()
}

fn numbered(all: &[u32]) -> String {
    all.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
}

fn threads(all: &[Said]) -> BTreeMap<u32, u64> {
    let after = |said: &Said, what: &str| -> Option<u64> {
        said.words.rsplit_once(what)?.1.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
    };
    all.iter().filter_map(|it| Some((after(it, "UID ")?.try_into().ok()?, after(it, "X-GM-THRID ")?))).collect()
}

/// A page of Gmail in the mailbox with this address, whichever others the person is signed in to.
fn at_gmail(address: &str, end: &str) -> String {
    format!("https://mail.google.com/mail/u/?authuser={}#{end}", coded(address))
}

fn thread_at(address: &str, thread: u64) -> String {
    at_gmail(address, &format!("all/{thread:x}"))
}

/// Gmail's own search for the first of these letters that has a name.
pub fn looked_for(address: &str, ids: &[String]) -> Option<String> {
    let id = ids.iter().find(|it| it.contains('@'))?;
    Some(at_gmail(&address.to_lowercase(), &format!("search/{}", coded(&format!("rfc822msgid:{id}")))))
}

/// Whatever is not plain in an address of the web, so that it says nothing else there.
fn coded(text: &str) -> String {
    let one = |b: u8| {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }
    };
    text.bytes().map(one).collect()
}

/// While this stays, a number means the same letter.
fn era(all: &[Said]) -> String {
    let one = |said: &Said| Some(said.words.split_once("UIDVALIDITY ")?.1.split(']').next()?.trim().to_owned());
    all.iter().find_map(one).unwrap_or_else(|| "0".into())
}

/// A day as mail servers write it.
fn on(day: u8, month: u8, year: u16) -> String {
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{day}-{}-{year}", months[usize::from(month.clamp(1, 12)) - 1])
}

fn day_of(text: &str) -> Option<String> {
    let mut all = text.split('T').next()?.splitn(3, '-');
    let (year, month, day) = (all.next()?.parse().ok()?, all.next()?.parse().ok()?, all.next()?.parse().ok()?);
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then(|| on(day, month, year))
}

fn read(letter: &[u8]) -> Option<Message<'_>> {
    MessageParser::default().parse(letter)
}

fn from(letter: &Message<'_>) -> (String, String) {
    let who = letter.from().and_then(|all| all.first());
    let text = |it: Option<&str>| it.unwrap_or_default().trim().to_owned();
    (text(who.and_then(|who| who.name())), text(who.and_then(|who| who.address())))
}

/// All that a letter says of itself. `id`: what it is called when it has no name of its own.
fn told(letter: &[u8], id: &str, own: &str) -> Option<Value> {
    let letter = read(letter)?;
    let (name, at) = from(&letter);
    let id = letter.message_id().map_or_else(|| id.to_owned(), flat);
    let first = |all: Option<mail_parser::TextList<'_>>| all.and_then(|all| all.first()).map(flat);
    let root = first(letter.references()).or_else(|| first(letter.in_reply_to()));
    let to = letter.to().and_then(|all| all.first()).map(|it| {
        let text = |it: Option<&str>| it.unwrap_or_default().trim().to_owned();
        json!({"name": text(it.name()), "at": text(it.address())})
    });
    let tos = letter.to().into_iter().chain(letter.cc()).flat_map(|all| all.mailboxes());
    let tos: Vec<_> = tos.filter_map(|it| it.address()).map(flat).take(TOS).collect();
    let heads = letter.headers();
    let says = |name: &str| heads.value(name).and_then(|it| it.as_text()).unwrap_or_default().trim().to_lowercase();
    let many = heads.list_unsubscribe().is_some()
        || heads.list_id().is_some()
        || ["bulk", "list", "junk"].contains(&&*says("Precedence"));
    let mine = at.to_lowercase() == own;
    // Nobody answers an invitation that a calendar sent for the person, or what they wrote to themself.
    let calendar = || letter.parts().any(|it| it.is_content_type("text", "calendar"));
    let alone = !tos.is_empty() && tos.iter().all(|it| it.to_lowercase() == own);
    let heads = goes::who_is_in(&letter);
    let gets = |begins| {
        let (to, cc) = whom(begins, mine, &heads, own);
        to.len() + cc.len()
    };
    let others = gets(Begins::All).saturating_sub(gets(Begins::Answer));
    let mut to_whom = letter.to().into_iter().flat_map(|all| all.mailboxes()).filter_map(|it| it.address());
    let only_them = !mine && others == 0 && to_whom.any(|it| it.trim().to_lowercase() == own);
    let back = heads.from.first().map(|it| address_of(it));
    let auto = !["", "no"].contains(&&*says("Auto-Submitted")) || mine && (alone || calendar());
    Some(json!({
        "id": id, "talk": root.unwrap_or_else(|| id.clone()), "name": name, "from": at, "to": to, "tos": tos,
        "subject": letter.subject().unwrap_or_default(), "text": letter.body_text(0).unwrap_or_default(),
        "at": letter.date().map(|it| it.to_timestamp() * 1000), "mine": mine, "bulk": many, "auto": auto,
        "others": others, "alone": only_them, "back": back,
    }))
}

/// Nothing that could begin another line of the head.
fn flat(text: &str) -> String {
    text.split(|c: char| c.is_control()).collect::<Vec<_>>().join(" ").trim().to_owned()
}

fn encoded(text: &str) -> String {
    if text.is_ascii() && text.len() < 900 {
        return text.into();
    }
    let mut all = vec![String::new()];
    for c in text.chars() {
        // One word is at most 75 long.
        if all.last().is_some_and(|last| last.len() + c.len_utf8() > 42) {
            all.push(String::new());
        }
        if let Some(last) = all.last_mut() {
            last.push(c);
        }
    }
    let one = |word: &String| format!("=?UTF-8?B?{}?=", STANDARD.encode(word));
    all.iter().map(one).collect::<Vec<_>>().join("\r\n ")
}

/// The answer to `to`, as it goes over the wire.
fn answer(address: &str, to: &str, letter: &Message<'_>, words: &str) -> String {
    let subject = flat(letter.subject().unwrap_or_default());
    let again = subject.to_lowercase().starts_with("re:");
    let subject = if again { subject } else { format!("Re: {subject}") };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let place = address.rsplit('@').next().unwrap_or_default();
    let mut all = format!("From: <{address}>\r\nTo: <{to}>\r\nSubject: {}\r\n", encoded(&subject));
    _ = write!(all, "Date: {}\r\n", DateTime::from_timestamp(now.cast_signed()).to_rfc822());
    _ = write!(all, "Message-ID: <{}@{place}>\r\n", Uuid::now_v7());
    if let Some(id) = letter.message_id().map(flat) {
        let before: Vec<String> = letter.references().into_iter().flat_map(|all| all.iter()).map(flat).collect();
        let before: String = before.iter().rev().take(20).rev().map(|id| format!("<{id}>\r\n ")).collect();
        _ = write!(all, "In-Reply-To: <{id}>\r\nReferences: {before}<{id}>\r\n");
    }
    all += "MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n";
    let body = STANDARD.encode(words.replace("\r\n", "\n").replace('\n', "\r\n"));
    for part in body.as_bytes().chunks(76) {
        all += &String::from_utf8_lossy(part);
        all += "\r\n";
    }
    all
}

/// The line, and its socket for how long one waits there.
struct Smtp(Wire, TcpStream);

impl Smtp {
    /// Its number, when it is one of those that say yes.
    fn heard(&mut self) -> Came<()> {
        loop {
            let line = line(&mut self.0)?;
            // `250-` goes on, `250 ` is the last one.
            if line.get(3) == Some(&b'-') {
                continue;
            }
            return match line.first() {
                Some(b'2' | b'3') => Ok(()),
                _ => no(format!("Not sent. The mail server says: {}", flat(&String::from_utf8_lossy(&line)))),
            };
        }
    }

    fn say(&mut self, words: &str) -> Came<()> {
        self.0.get_mut().write_all(words.as_bytes())?;
        self.0.get_mut().write_all(b"\r\n")?;
        self.0.get_mut().flush()?;
        self.heard()
    }

    fn open(of: &Mailbox) -> Came<Self> {
        let (name, mut wire) = (host(&of.smtp), dial(&of.smtp)?);
        let socket = wire.try_clone()?;
        let mut me = if own(name) {
            Self(BufReader::new(Box::new(wire)), socket)
        } else if of.smtp.ends_with(":465") {
            Self(BufReader::new(sealed(wire, name)?), socket)
        } else {
            let mut plain = Self(BufReader::new(Box::new(wire.try_clone()?)), wire.try_clone()?);
            plain.heard()?;
            plain.say("EHLO nova")?;
            plain.say("STARTTLS")?;
            // What somebody slipped in before the seal is not listened to.
            if !plain.0.buffer().is_empty() {
                return no(format!("Couldn't connect to {name} securely."));
            }
            wire.flush()?;
            let mut me = Self(BufReader::new(sealed(wire, name)?), socket);
            me.say("EHLO nova")?;
            return me.known(of);
        };
        me.heard()?;
        me.say("EHLO nova")?;
        me.known(of)
    }

    fn known(mut self, of: &Mailbox) -> Came<Self> {
        let who = STANDARD.encode(format!("\0{}\0{}", of.address, of.password));
        match self.say(&format!("AUTH PLAIN {who}")) {
            Err(Fault::No(_)) => no("Not sent. The mail server didn't accept this password for sending."),
            other => other.map(|()| self),
        }
    }
}

impl Mailbox {
    /// Says by itself when something came into the inbox, or was read or put away elsewhere, on a line of its own. To say
    /// `on` twice is to say it once. A password that is not taken is an answer, and it is not said again and again.
    fn hears(&self, on: bool) -> Came<Value> {
        let now = self.listens.load(Relaxed);
        if on == (now % 2 == 1) {
            return Ok(json!({}));
        }
        let me = now + 1;
        self.listens.store(me, Relaxed);
        if !on {
            return Ok(json!({}));
        }
        let (address, imap, smtp) = (self.address.clone(), self.imap.clone(), self.smtp.clone());
        let (password, listens) = (self.password.clone(), self.listens.clone());
        let (begun, begins) = mpsc::channel();
        std::thread::spawn(move || {
            let me_too = Self { address, imap, smtp, password, open: None, had: Had::default(), listens };
            _ = me_too.listens(me, &begun);
            _ = me_too.listens.compare_exchange(me, me + 1, Relaxed, Relaxed);
        });
        begins.recv().unwrap_or_else(|_| no("The mail server isn't responding.")).map(|()| json!({}))
    }

    /// Ends when nobody wants it any more, or when the password is not taken. A line that ended it draws anew, after a pause.
    fn listens(&self, me: u64, begun: &mpsc::Sender<Came<()>>) -> Came<()> {
        let goes_on = || self.listens.load(Relaxed) == me;
        // In steps, so that it ends soon after nobody wants it any more.
        let rests = |long: Duration| {
            let began = Instant::now();
            while goes_on() && began.elapsed() < long {
                std::thread::sleep(PATIENCE.min(long.saturating_sub(began.elapsed())));
            }
        };
        let listen = |imap: &mut Imap, had: &mut Option<(String, Vec<u32>)>| -> Came<()> {
            let mut pause = NOTHING_NEW;
            let mut said = false;
            while goes_on() {
                let now = Some((imap.inbox()?, imap.search("UNSEEN")?));
                let new = *had != now;
                if had.is_some() && new {
                    tell(&json!({"jsonrpc": "2.0", "method": CHANGED}))?;
                }
                *had = now;
                if said && !new {
                    rests(pause);
                    pause = (pause * 2).min(QUIET);
                } else {
                    pause = NOTHING_NEW;
                }
                said = imap.idles(&goes_on)?;
            }
            Ok(())
        };
        let (mut had, mut pause, mut first) = (None, RESTS, Some(begun));
        let mut begins = |with: Came<()>| first.take().map_or(Ok(()), |it| it.send(with).or(Ok(())));
        while goes_on() {
            let began = Instant::now();
            match Imap::open(self).and_then(|mut it| Ok(it.can("IDLE")?.then_some(it))) {
                Ok(Some(mut imap)) => {
                    begins(Ok(()))?;
                    _ = listen(&mut imap, &mut had);
                }
                // One that says nothing by itself Nova asks now and then, as before.
                Ok(None) => {
                    begins(Ok(()))?;
                    while goes_on() {
                        std::thread::park_timeout(PATIENCE);
                    }
                    return Ok(());
                }
                Err(Fault::No(why)) if is_not_taken(&why) => return begins(no(why)),
                // The letters come without it, so it is no fault of the mailbox.
                Err(_) => begins(Ok(()))?,
            }
            if began.elapsed() >= QUIET {
                pause = RESTS;
            }
            rests(pause);
            pause = (pause * 2).min(LONGEST);
        }
        Ok(())
    }

    /// With the connection that is there, or once more with a new one: they do not last for ever.
    fn with<T>(&mut self, does: impl Fn(&mut Imap) -> Came<T>) -> Came<T> {
        if let Some(mut imap) = self.open.take()
            && let Ok(came) = does(&mut imap)
        {
            self.open = Some(imap);
            return Ok(came);
        }
        let mut imap = Imap::open(self)?;
        let came = does(&mut imap)?;
        self.open = Some(imap);
        Ok(came)
    }

    fn unread(&mut self) -> Came<Value> {
        let own = self.address.to_lowercase();
        self.with(|imap| {
            let era = imap.inbox()?;
            let mut all = imap.search("UNSEEN")?;
            let newest = all.split_off(all.len().saturating_sub(MOST));
            // A letter never changes, so each comes over the line once. Without an era nobody knows what a number means now.
            let had = imap.had.clone();
            let (then, all) = &mut *had.borrow_mut();
            let same = *then == era && era != "0";
            all.retain(|number, letter| same && !letter.is_empty() && newest.contains(number));
            then.clone_from(&era);
            let new: Vec<_> = newest.into_iter().filter(|number| !all.contains_key(number)).collect();
            if !new.is_empty() {
                all.extend(imap.letters(&numbered(&new), PART)?);
            }
            let most = FIRST.max(TOGETHER / all.len().max(1));
            let one = |(number, letter): (&u32, &Vec<u8>)| {
                let cut = letter.len() >= PART;
                let letter = read(letter)?;
                let (name, at) = from(&letter);
                if at.to_lowercase() == own {
                    return None;
                }
                let who = if name.is_empty() { at } else { format!("{name} <{at}>") };
                let first = letter.body_preview(most).unwrap_or_default();
                let subject = letter.subject().unwrap_or_default();
                let whole = !cut && letter.body_text(0).is_none_or(|all| all.len() <= most);
                let ext = letter.message_id().map_or_else(|| format!("{era}-{number}"), flat);
                Some(json!({"id": format!("{era}-{number}"), "ext": ext, "from": who, "subject": subject, "snippet": first, "whole": whole}))
            };
            Ok(all.iter().rev().filter_map(one).collect())
        })
    }

    /// The newest letters of which all of this is so: read or not, in the inbox or put away.
    fn finds(&mut self, asks: &Value) -> Came<Value> {
        let said = |name: &str| asks[name].as_str().map(flat).filter(|it| !it.is_empty());
        let mut what = vec![];
        for (name, word) in [("since", "SINCE"), ("before", "BEFORE")] {
            if let Some(day) = said(name) {
                let Some(day) = day_of(&day) else { return no(format!("{name}: a day like 2026-12-28.")) };
                what.push((format!("{word} {day}"), String::new()));
            }
        }
        what.extend(said("from").map(|it| ("FROM".to_owned(), it)));
        what.extend(said("words").map(|it| ("TEXT".to_owned(), it)));
        if asks["unread"] == true {
            what.push(("UNSEEN".into(), String::new()));
        }
        // Where all of it lies in one place, there is also what the person wrote.
        let own = self.address.to_lowercase();
        if said("from").is_none() || asks["unread"] == true {
            what.push(("NOT FROM".into(), self.address.clone()));
        }
        let most = asks["count"].as_u64().unwrap_or(SOME).clamp(1, FOUND) as usize;
        self.with(|imap| {
            let what: Vec<_> = what.iter().map(|(name, words)| (&**name, words.clone())).collect();
            let all = imap.called("\\all")?;
            let folders = match all {
                Some(all) => vec![("all-", Some(all))],
                None => vec![("", None), ("archive-", imap.called("\\archive")?)],
            };
            let (mut found, mut many) = (vec![], 0);
            for (place, name) in folders {
                let era = match &name {
                    Some(name) => era(&imap.ask(&format!("EXAMINE \"{name}\""))?),
                    None if place.is_empty() => imap.inbox()?,
                    None => continue,
                };
                let mut numbers = imap.search_for(&what)?;
                many += numbers.len();
                // Where mail is put away its numbers say when that was, and not when it came.
                let numbers = numbers.split_off(numbers.len().saturating_sub(LOOKED));
                if numbers.is_empty() {
                    continue;
                }
                let numbers = imap.newest(&numbers, most)?;
                let which = numbers.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
                let flags = imap.ask(&format!("UID FETCH {which} (UID FLAGS)"))?;
                let seen = having(&flags, "\\seen");
                for (number, letter) in imap.letters(&which, PART)? {
                    let Some(letter) = read(&letter) else { continue };
                    let (name, at) = from(&letter);
                    let mine = at.to_lowercase() == own;
                    let day = letter.date();
                    found.push((
                        day.map_or(0, |it| it.to_timestamp()),
                        number,
                        json!({
                            "id": format!("{place}{era}-{number}"),
                            "from": if name.is_empty() { at } else { format!("{name} <{at}>") },
                            "subject": letter.subject().unwrap_or_default(),
                            "at": day.map(|it| it.to_rfc3339()),
                            "mine": mine, "unread": !mine && !seen.contains(&number),
                            "snippet": letter.body_preview(FIRST).unwrap_or_default(),
                        }),
                    ));
                }
            }
            found.sort_by_key(|(at, number, _)| std::cmp::Reverse((*at, *number)));
            found.truncate(most);
            let mail: Vec<_> = found.into_iter().map(|it| it.2).collect();
            Ok(json!({"found": many, "mail": mail}))
        })
    }

    /// The next letters after the one with this number, read or not, with all that tells which talk they belong to. When
    /// the numbers of the folder mean others than in `era`, it begins anew. `newest`: of all these the last ones.
    fn brings(&mut self, sent: bool, was: &str, after: u32, newest: bool) -> Came<Value> {
        let own = self.address.to_lowercase();
        self.with(|imap| {
            let gmail = imap.is_gmail()?;
            let Some(era) = imap.folder(sent)? else {
                return Ok(json!({"era": "", "last": 0, "more": false, "mail": [], "gmail": gmail}));
            };
            let after = if era == was { after } else { 0 };
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs().cast_signed();
            let mut all = if after == 0 {
                let day = DateTime::from_timestamp(now - DAYS * 86_400);
                imap.search(&format!("SINCE {}", on(day.day, day.month, day.year)))?
            } else {
                // The last one always answers to `n:*`, also when it is older.
                imap.search(&format!("UID {}:*", after + 1))?
            };
            all.retain(|number| *number > after);
            let more = all.len() > PACK;
            all.drain(..if newest { all.len().saturating_sub(PACK) } else { 0 });
            all.truncate(PACK);
            let Some(last) = all.last().copied() else {
                return Ok(json!({"era": era, "last": after, "more": false, "mail": [], "gmail": gmail}));
            };
            let which = all.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
            let flags = imap.ask(&format!("UID FETCH {which} (UID FLAGS)"))?;
            let seen = having(&flags, "\\seen");
            // Its own mark, and what it put with the adverts, networks and forums. It may be read with the same password.
            let (mut important, mut aside, mut talks) = (None, vec![], BTreeMap::new());
            // Receipts, bills and what else a program sends about something of the person.
            let mut programs = vec![];
            if sent && gmail {
                talks = imap.threads(&all)?;
            } else if gmail {
                let said = imap.ask(&format!("UID FETCH {which} (UID X-GM-LABELS X-GM-THRID)"))?;
                important = Some(having(&said, "\\important"));
                talks = threads(&said);
                for name in ["promotions", "social", "forums"] {
                    aside.extend(imap.search(&format!("UID {which} X-GM-RAW \"category:{name}\""))?);
                }
                programs = imap.search(&format!("UID {which} X-GM-RAW \"category:updates\""))?;
            }
            // Each folder counts for itself: the first one that was sent is not the first one that came.
            let folder = if sent { "sent-" } else { "" };
            let one = |(number, letter): (u32, Vec<u8>)| {
                let mut it = told(&letter, &format!("{folder}{era}-{number}"), &own)?;
                if sent {
                    (it["mine"], it["seen"]) = (json!(true), json!(true));
                } else {
                    it["seen"] = json!(it["mine"] == true || seen.contains(&number));
                }
                it["important"] = json!(important.as_ref().map(|all| all.contains(&number)));
                it["aside"] = json!(aside.contains(&number));
                if aside.contains(&number) || programs.contains(&number) {
                    it["alone"] = json!(false);
                }
                it["url"] = json!(talks.get(&number).map(|it| thread_at(&own, *it)));
                Some(it)
            };
            let mail: Vec<Value> = imap.letters(&which, PART)?.into_iter().filter_map(one).collect();
            Ok(json!({"era": era, "last": last, "more": more, "mail": mail, "gmail": gmail}))
        })
    }

    /// Marks these letters of the inbox as read, or as unread again, and nothing else. Gives those that were not so before:
    /// only these are ever turned back.
    fn marks(&mut self, ids: &[&str], seen: bool) -> Came<Value> {
        let (was, how) = if seen { ("UNSEEN", '+') } else { ("SEEN", '-') };
        // Also what an earlier try has done before its connection went.
        let changed = std::cell::RefCell::new(std::collections::BTreeSet::new());
        self.with(|imap| {
            let now = era(&imap.ask("SELECT INBOX")?);
            let mut all = vec![];
            for id in ids {
                // One without a name of its own has its number, which means the same letter only while the inbox stays.
                let numbered = id.split_once('-').and_then(|(era, n)| Some((era, n.parse::<u32>().ok()?)));
                let found = match numbered {
                    Some((era, _)) if era != now => vec![],
                    Some((_, n)) => imap.search(&format!("{was} UID {n}"))?,
                    None => imap.search_for(&[(was, String::new()), ("HEADER Message-ID", format!("<{id}>"))])?,
                };
                if !found.is_empty() {
                    changed.borrow_mut().insert((*id).to_owned());
                    all.extend(found);
                }
            }
            if !all.is_empty() {
                imap.ask(&format!("UID STORE {} {how}FLAGS.SILENT (\\Seen)", numbered(&all)))?;
            }
            // From here on it only looks again.
            imap.inbox().map(|_| ())
        })?;
        Ok(json!({"changed": changed.into_inner()}))
    }

    /// The page of the conversation in which the first of these letters stands that is there. Of one that Gmail does not
    /// give a number for it is Gmail's own search for that letter. Nothing: this is no Gmail.
    fn place(&mut self, ids: &[String]) -> Came<Value> {
        let own = self.address.to_lowercase();
        let thread = self.with(|imap| if imap.is_gmail()? { imap.thread_of(ids).map(Some) } else { Ok(None) })?;
        let url = thread.and_then(|it| it.map(|it| thread_at(&own, it)).or_else(|| looked_for(&own, ids)));
        Ok(json!({"url": url}))
    }

    /// The letters of the conversation in which these stand that are not among these, also those that the person sent or
    /// put away.
    fn whole_talk(&mut self, had: &[String]) -> Came<Value> {
        let own = self.address.to_lowercase();
        self.with(|imap| {
            let (mut mail, mut url) = (BTreeMap::new(), None);
            let mut takes = |imap: &mut Imap, found: Vec<u32>, place: &str| -> Came<Vec<String>> {
                let mut new = imap.names(&newest_of(found, TALK))?;
                // Also those that are here already name the ones before them.
                let near: Vec<_> = new.iter().flat_map(|it| it.2.iter().chain([&it.1])).cloned().collect();
                new.retain(|it| !had.contains(&it.1) && !mail.contains_key(&it.1));
                if new.is_empty() {
                    return Ok(near);
                }
                let numbers: Vec<_> = new.iter().map(|it| it.0).collect();
                // Only what lies in the inbox can still be unread for them.
                let mut having = |what: &str, is: &str| -> Came<Vec<u32>> {
                    Ok(having(&imap.ask(&format!("UID FETCH {} (UID {what})", numbered(&numbers)))?, is))
                };
                let seen = if place == "inbox" { having("FLAGS", "\\seen")? } else { numbers.clone() };
                let sent = match place {
                    "sent" => numbers.clone(),
                    "all" => having("X-GM-LABELS", "\\sent")?,
                    _ => vec![],
                };
                for (n, letter) in imap.letters(&numbered(&numbers), PART)? {
                    if let Some(mut it) = told(&letter, "", &own) {
                        it["seen"] = json!(seen.contains(&n));
                        if sent.contains(&n) {
                            it["mine"] = json!(true);
                        }
                        mail.insert(it["id"].as_str().unwrap_or_default().to_owned(), it);
                    }
                }
                Ok(near)
            };
            if imap.is_gmail()? {
                if let (Some(thread), Some(all)) = (imap.thread_of(had)?, imap.called("\\all")?) {
                    imap.ask(&format!("EXAMINE \"{all}\""))?;
                    let found = imap.search(&format!("ALL X-GM-THRID {thread}"))?;
                    takes(imap, found, "all")?;
                    url = Some(thread_at(&own, thread));
                }
            } else {
                let mut asks: Vec<String> = had.iter().filter(|it| it.contains('@')).take(BY).cloned().collect();
                let mut asked = BTreeSet::new();
                for _ in 0..ROUNDS {
                    asked.extend(asks.iter().cloned());
                    let mut new = BTreeSet::new();
                    let places = [
                        ("sent", imap.sent()?),
                        ("archive", imap.called("\\archive")?),
                        ("inbox", Some("INBOX".into())),
                    ];
                    for (place, name) in places {
                        let Some(name) = name else { continue };
                        imap.ask(&format!("EXAMINE \"{name}\""))?;
                        let mut found = BTreeSet::new();
                        for id in &asks {
                            let id = format!("<{id}>");
                            let heads = ["OR HEADER Message-ID", "OR HEADER In-Reply-To", "HEADER References"];
                            found.extend(imap.search_for(&heads.map(|it| (it, id.clone())))?);
                        }
                        new.extend(takes(imap, found.into_iter().collect(), place)?);
                    }
                    asks = new.into_iter().filter(|it| !asked.contains(it)).take(2 * BY).collect();
                    if asks.is_empty() {
                        break;
                    }
                }
            }
            Ok(json!({"mail": mail.into_values().collect::<Vec<_>>(), "url": url}))
        })
    }

    fn letter(&mut self, id: &str) -> Came<Vec<u8>> {
        let gone = || Fault::No("This email no longer exists.".into());
        // One that was found somewhere else than in the inbox says so.
        let places = [("all-", "\\all"), ("archive-", "\\archive")];
        let place = places.into_iter().find_map(|(place, what)| Some((id.strip_prefix(place)?, what)));
        let (id, place) = place.map_or((id, None), |(id, what)| (id, Some(what)));
        let (era_then, number) = id.split_once('-').ok_or_else(gone)?;
        let number: u32 = number.parse().map_err(|_| gone())?;
        self.with(|imap| {
            let now = match place {
                None => imap.inbox()?,
                Some(what) => {
                    let name = imap.called(what)?.ok_or_else(gone)?;
                    era(&imap.ask(&format!("EXAMINE \"{name}\""))?)
                }
            };
            if now != era_then {
                return Err(gone());
            }
            imap.letters(&number.to_string(), WHOLE)?.pop().map(|(_, letter)| letter).ok_or_else(gone)
        })
    }

    fn whole(&mut self, id: &str) -> Came<Value> {
        let letter = self.letter(id)?;
        let Some(letter) = read(&letter) else { return no("Couldn't read this email.") };
        let (name, at) = from(&letter);
        let text = letter.body_text(0).unwrap_or_default();
        Ok(json!({
            "id": id, "from": format!("{name} <{at}>"), "subject": letter.subject().unwrap_or_default(), "text": text,
        }))
    }

    /// `Lost` only when it may have left.
    fn reply(&mut self, id: &str, words: &str) -> Came<Value> {
        let letter = self.letter(id).map_err(|fault| Fault::No(fault.words()))?;
        let Some(letter) = read(&letter) else { return no("Couldn't read this email.") };
        let (_, to) = from(&letter);
        if !is_address(&to) {
            return no("You can't reply to this email.");
        }
        let all = answer(&self.address, &to, &letter, words);
        self.delivers(&[to], &all)?;
        self.keeps(&all);
        Ok(json!("It was sent."))
    }
}

fn tools() -> Value {
    let id = json!({"type": "string", "description": "The id of the mail, as list_unread_mail or find_mail gives it"});
    let text = |says: &str| json!({"type": "string", "description": says});
    json!([
        {"name": "list_unread_mail", "description": "The newest unread mail in the person's inbox. whole: its snippet is all of it. Marks nothing as read. What they have read already is only in find_mail.",
         "inputSchema": {"type": "object", "properties": {}}, "annotations": {"readOnlyHint": true}},
        {"name": "find_mail", "description": "The newest mail that came, read, unread and archived, or of it only what fits all that you give. With nothing given: the newest. found: how many there are. Marks nothing as read.",
         "inputSchema": {"type": "object", "properties": {
            "from": text("A name or an address, or a part of it"), "words": text("Somewhere in the mail"),
            "since": text("2026-12-28, from this day on"), "before": text("2026-12-28, before this day"),
            "unread": {"type": "boolean", "description": "Only what is not read"},
            "count": {"type": "integer", "description": "At most 50, else 10"}}},
         "annotations": {"readOnlyHint": true}},
        {"name": "read_mail", "description": "All of one mail. Does not mark it as read.",
         "inputSchema": {"type": "object", "properties": {"id": id}, "required": ["id"]},
         "annotations": {"readOnlyHint": true}},
        {"name": "reply_to_mail", "description": "Answers the one who wrote this mail. Only the person sends it.",
         "inputSchema": {"type": "object", "properties": {"id": id, "body": {"type": "string"}}, "required": ["id", "body"]},
         "annotations": {"readOnlyHint": false}},
    ])
}

/// Runs until who started it closes its end.
pub fn program(args: &[String]) -> ExitCode {
    let (address, imap, smtp) = match (args, std::env::var(ADDRESS)) {
        ([imap, smtp], Ok(address)) => (address, imap, smtp),
        // An engine from before its update starts it so until it ends.
        ([address, imap, smtp], _) => (address.clone(), imap, smtp),
        _ => {
            eprintln!("{ADDRESS}=<address> mcp mailbox <imap> <smtp>");
            return ExitCode::FAILURE;
        }
    };
    let password = std::env::var(PASSWORD).unwrap_or_default();
    let mut mailbox = Mailbox {
        address,
        imap: imap.clone(),
        smtp: smtp.clone(),
        password,
        open: None,
        had: Had::default(),
        listens: Arc::default(),
    };
    // It may be asked in both ways what it speaks. A wrong password is said once.
    let mut well = None;
    for line in io::stdin().lock().split(b'\n') {
        let Ok(line) = line else { break };
        let Ok(line) = serde_json::from_slice::<Value>(&line[..line.len().min(LINE)]) else { continue };
        let Some(id) = line.get("id").filter(|id| !id.is_null()) else { continue };
        let (method, params) = (line["method"].as_str().unwrap_or_default(), &line["params"]);
        let give = |result: Value| json!({"jsonrpc": "2.0", "id": id, "result": result});
        let wrong = |words: String| json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": words}});
        let answer = match method {
            // Who gives a wrong password hears it now, and not with the first look.
            "server/discover" | "initialize" => match well.get_or_insert_with(|| check(&mut mailbox)) {
                // Nothing of a call stays here for the next one but the open line, and that is the person's for all.
                Ok(()) if method == "server/discover" => give(json!({"resultType": "complete",
                    "supportedVersions": [NEWEST], "capabilities": {"tools": {}}, "ttlMs": 0, "cacheScope": "private"})),
                Ok(()) => {
                    let version = params["protocolVersion"].as_str().filter(|v| KNOWN.contains(v)).unwrap_or(PROTOCOL);
                    let me = json!({"name": "mailbox", "version": env!("CARGO_PKG_VERSION")});
                    give(json!({"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": me}))
                }
                Err(fault) => wrong(fault.clone().words()),
            },
            "ping" => give(json!({})),
            "tools/list" => give(json!({"tools": tools()})),
            "tools/call" => {
                let told = |name: &str| params["arguments"][name].as_str().unwrap_or_default();
                let done = match params["name"].as_str().unwrap_or_default() {
                    "list_unread_mail" => mailbox.unread(),
                    "find_mail" => mailbox.finds(&params["arguments"]),
                    "read_mail" => mailbox.whole(told("id")),
                    HEADS => mailbox.heads(told("id")),
                    FILES => mailbox.files(told("id"), std::path::Path::new(told("folder"))),
                    BRINGS => {
                        let after =
                            params["arguments"]["after"].as_u64().and_then(|it| it.try_into().ok()).unwrap_or(0);
                        let is = |name: &str| params["arguments"][name] == true;
                        mailbox.brings(is("sent"), told("era"), after, is("newest"))
                    }
                    HEARS => mailbox.hears(params["arguments"]["on"] == true),
                    NAMES_FILES | TAKES_FILE => {
                        let ids = params["arguments"]["ids"].as_array().into_iter().flatten();
                        let ids: Vec<_> = ids.filter_map(Value::as_str).map(flat).filter(|it| !it.is_empty()).collect();
                        let takes = params["name"] == TAKES_FILE;
                        if takes {
                            mailbox.takes_file(&ids, told("part"), told("to"))
                        } else {
                            mailbox.names_files(&ids)
                        }
                    }
                    PLACE | WHOLE_TALK => {
                        let ids = params["arguments"]["ids"].as_array().into_iter().flatten();
                        let ids: Vec<_> = ids.filter_map(Value::as_str).map(flat).filter(|it| !it.is_empty()).collect();
                        if params["name"] == PLACE { mailbox.place(&ids) } else { mailbox.whole_talk(&ids) }
                    }
                    MARKS => {
                        let ids = params["arguments"]["ids"].as_array().into_iter().flatten();
                        let ids: Vec<_> = ids.filter_map(Value::as_str).filter(|it| !it.is_empty()).collect();
                        match params["arguments"]["seen"].as_bool() {
                            Some(seen) => mailbox.marks(&ids, seen),
                            None => no("Read, or not?"),
                        }
                    }
                    name @ ("reply_to_mail" | SENDS) => {
                        let sends = name == SENDS;
                        let done = if sends {
                            mailbox.sends(&params["arguments"])
                        } else {
                            mailbox.reply(told("id"), told("body"))
                        };
                        // Nobody knows whether it left. To say nothing and end is how one says that here.
                        if let Err(Fault::Lost(_)) = done {
                            return ExitCode::FAILURE;
                        }
                        done
                    }
                    _ => no("There is no such tool."),
                };
                match done {
                    Ok(value) => came(id, &value.to_string(), false),
                    Err(fault) => came(id, &fault.words(), true),
                }
            }
            _ => wrong("Nova does not do this.".into()),
        };
        if tell(&answer).is_err() {
            break;
        }
    }
    ExitCode::SUCCESS
}

fn check(mailbox: &mut Mailbox) -> Came<()> {
    if !is_address(&mailbox.address) {
        return no("Enter a valid email address.");
    }
    if mailbox.password.is_empty() || !mailbox.password.chars().all(|c| c.is_ascii_graphic()) {
        return no("This isn't an app password.");
    }
    mailbox.with(|imap| imap.inbox().map(|_| ()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::ErrorKind;

    const MAIL: &str = "imap.example:993";

    #[test]
    fn mail_reports_which_step_failed_without_asking_for_another_sign_in() {
        let address = SocketAddr::from(([192, 0, 2, 1], 993));
        let why = |kind: Option<ErrorKind>| {
            let resolve = || kind.map(|_| std::iter::once(address)).ok_or_else(|| io::Error::from(ErrorKind::NotFound));
            let connect = |_: &SocketAddr, _| Err::<(), _>(io::Error::from(kind.unwrap()));
            let words = connect_to(MAIL, resolve, connect).unwrap_err().words();
            assert!(!is_not_taken(&words) && !words.contains("password") && words.contains(MAIL), "{words}");
            words
        };
        assert!(why(None).contains("find"));
        assert!(why(Some(ErrorKind::ConnectionRefused)).contains("refused"));
        assert!(why(Some(ErrorKind::TimedOut)).contains("timed out"));
        assert!(why(Some(ErrorKind::PermissionDenied)).contains("blocked"));
    }

    #[test]
    fn mail_tries_the_other_address_family_before_waiting_on_two_silent_addresses() {
        let addresses: [SocketAddr; 3] =
            ["[2001:db8::1]:993", "[2001:db8::2]:993", "192.0.2.1:993"].map(|s| s.parse().unwrap());
        for order in [addresses, [addresses[2], addresses[0], addresses[1]]] {
            let mut tried = vec![];
            let answer = connect_to(
                MAIL,
                || Ok(order.into_iter()),
                |at, wait| {
                    tried.push((*at, wait));
                    if at.is_ipv4() { Ok(7) } else { Err(io::Error::from(ErrorKind::TimedOut)) }
                },
            );
            assert_eq!(answer.unwrap(), 7);
            if order[0].is_ipv6() {
                assert_eq!(tried.len(), 2);
                assert!(tried[0].1 <= Duration::from_secs(2));
            } else {
                assert_eq!(tried.len(), 1);
            }
        }
    }

    #[test]
    fn mail_leaves_time_for_the_last_server_and_revisits_a_slow_first_route() {
        let addresses = [1, 2, 3].map(|n| SocketAddr::from(([192, 0, 2, n], 993)));
        let mut spent = Duration::ZERO;
        let result = connect_to(
            MAIL,
            || Ok(addresses.into_iter()),
            |at, wait| {
                if *at == addresses[2] && spent < PATIENCE {
                    return Ok(3);
                }
                spent += wait;
                Err(io::Error::from(ErrorKind::TimedOut))
            },
        );
        assert_eq!(result.unwrap(), 3);

        let first: SocketAddr = "[2001:db8::1]:993".parse().unwrap();
        let mut tried = vec![];
        let result = connect_to(
            MAIL,
            || Ok([first, addresses[0]].into_iter()),
            |at, wait| {
                tried.push(*at);
                if *at != first {
                    Err(io::Error::from(ErrorKind::ConnectionRefused))
                } else if wait < Duration::from_secs(4) {
                    Err(io::Error::from(ErrorKind::TimedOut))
                } else {
                    Ok(1)
                }
            },
        );
        assert_eq!(result.unwrap(), 1);
        assert_eq!(tried, [first, addresses[0], first]);
    }

    #[test]
    fn mail_keeps_the_specific_error_and_reserves_a_real_retry() {
        let first: SocketAddr = "[2001:db8::1]:993".parse().unwrap();
        let second = SocketAddr::from(([192, 0, 2, 1], 993));
        let why = connect_to(
            MAIL,
            || Ok([first, second].into_iter()),
            |at, _| {
                let kind = if *at == first { ErrorKind::PermissionDenied } else { ErrorKind::NetworkUnreachable };
                Err::<(), _>(io::Error::from(kind))
            },
        )
        .unwrap_err()
        .words();
        assert!(why.contains("blocked"), "{why}");

        let mut tried = vec![];
        let mut reserved = Duration::ZERO;
        connect_to(
            MAIL,
            || Ok(std::iter::once(first).chain((1..=5).map(|n| SocketAddr::from(([192, 0, 2, n], 993))))),
            |at, wait| {
                let remaining = 7 - tried.len();
                tried.push(*at);
                if tried.len() == 2 {
                    // If every alternative uses its whole share, enough remains to retry the first.
                    reserved = PATIENCE.saturating_sub(Duration::from_secs(2) + wait * (remaining - 1) as u32);
                }
                if *at == first && wait >= Duration::from_secs(4) {
                    Ok(())
                } else {
                    Err(io::Error::from(ErrorKind::TimedOut))
                }
            },
        )
        .unwrap();
        assert_eq!(tried.len(), 7);
        assert!(reserved >= Duration::from_secs(7), "{reserved:?}");
    }

    #[test]
    fn mail_does_not_repeat_an_unknown_lookup_error() {
        let mut calls = 0;
        let result = connect_to(
            MAIL,
            || {
                calls += 1;
                Err::<std::iter::Empty<SocketAddr>, _>(io::Error::other("unknown host"))
            },
            |_, _| Ok(()),
        );
        assert!(result.is_err());
        assert_eq!(calls, 1);
    }

    #[cfg(windows)]
    #[test]
    fn mail_retries_only_a_temporary_winsock_lookup_failure() {
        for (code, expected) in [(11002, 2), (11001, 1)] {
            let mut calls = 0;
            let result = connect_to(
                MAIL,
                || {
                    calls += 1;
                    Err::<std::iter::Empty<SocketAddr>, _>(io::Error::from_raw_os_error(code))
                },
                |_, _| -> io::Result<()> { panic!("cannot connect until lookup succeeds") },
            );
            assert!(result.is_err());
            assert_eq!(calls, expected, "Winsock {code}");
        }
    }

    #[test]
    fn mail_recovers_from_a_transient_lookup_failure_once() {
        let mut calls = 0;
        let resolve = || {
            calls += 1;
            if calls == 1 {
                return Err(io::Error::from(ErrorKind::TimedOut));
            }
            Ok(std::iter::once(SocketAddr::from(([192, 0, 2, 2], 993))))
        };
        assert_eq!(connect_to(MAIL, resolve, |_, _| Ok(9)).unwrap(), 9);
        assert_eq!(calls, 2);
    }
}
