//! A pretend mail server for tests, on this computer only: just enough of IMAP and SMTP for one mailbox.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex, PoisonError},
    thread,
};

#[derive(Default)]
struct Post {
    password: String,
    letters: Vec<String>,
    /// What they have put away. Gmail has a place where all of it is, and others have one for this alone.
    archived: Vec<String>,
    /// What the person wrote.
    wrote: Vec<String>,
    /// So many of the first ones they have read.
    read: usize,
    /// It is Gmail: its number, whether it is important there, and in which category it lies.
    marks: Vec<(usize, bool, String)>,
    /// Every line that came, without the password.
    heard: Vec<String>,
    sent: Vec<String>,
    kept: Vec<String>,
    /// The connection ends when a letter is to be sent: before its words, or after them.
    cut: Option<Cut>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cut {
    Before,
    After,
}

#[derive(Clone)]
pub struct PostOffice {
    pub imap: String,
    pub smtp: String,
    post: Arc<Mutex<Post>>,
}

impl PostOffice {
    pub fn open(password: &str, letters: &[&str]) -> io::Result<Self> {
        let letters = letters.iter().map(|it| it.replace('\n', "\r\n")).collect();
        let post = Arc::new(Mutex::new(Post { password: password.into(), letters, ..Post::default() }));
        let listen = |serves: fn(TcpStream, &Mutex<Post>) -> io::Result<()>| {
            let door = TcpListener::bind("127.0.0.1:0")?;
            let (at, post) = (door.local_addr()?.to_string(), post.clone());
            thread::spawn(move || {
                for wire in door.incoming().flatten() {
                    let post = post.clone();
                    thread::spawn(move || serves(wire, &post));
                }
            });
            io::Result::Ok(at)
        };
        Ok(Self { imap: listen(imap)?, smtp: listen(smtp)?, post: post.clone() })
    }

    fn post(&self) -> std::sync::MutexGuard<'_, Post> {
        lock(&self.post)
    }

    pub fn comes(&self, letter: &str) {
        self.post().letters.push(letter.replace('\n', "\r\n"));
    }

    pub fn archives(&self, letter: &str) {
        self.post().archived.push(letter.replace('\n', "\r\n"));
    }

    pub fn writes(&self, letter: &str) {
        self.post().wrote.push(letter.replace('\n', "\r\n"));
    }

    /// The person has read so many, from the oldest on.
    pub fn reads(&self, many: usize) {
        self.post().read = many;
    }

    /// It is Gmail from now on, which says this of the letter with this number, from one on.
    pub fn marks(&self, number: usize, important: bool, category: &str) {
        self.post().marks.push((number, important, category.into()));
    }

    pub fn password(&self, password: &str) {
        self.post().password = password.into();
    }

    pub fn cut(&self, cut: Option<Cut>) {
        self.post().cut = cut;
    }

    pub fn heard(&self) -> Vec<String> {
        self.post().heard.clone()
    }

    pub fn sent(&self) -> Vec<String> {
        self.post().sent.clone()
    }

    /// What was put among what is sent.
    pub fn kept(&self) -> Vec<String> {
        self.post().kept.clone()
    }
}

fn lock(post: &Mutex<Post>) -> std::sync::MutexGuard<'_, Post> {
    post.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The numbers of those of which all of this is so, as a mail server finds them. With one word that it does not know it
/// finds nothing.
fn found(post: &Post, folder: &str, what: &str) -> Option<Vec<usize>> {
    let letters = post.folder(folder);
    let day = |text: &str| {
        let mut all = text.split('-');
        let (day, month, year) = (all.next()?.parse::<i64>().ok()?, all.next()?, all.next()?.parse::<i64>().ok()?);
        let month = "JanFebMarAprMayJunJulAugSepOctNovDec".find(month)? as i64 / 3 + 1;
        Some(year * 10_000 + month * 100 + day)
    };
    let mut rest = what.trim_start();
    let mut word = || {
        let text = rest.trim_start();
        let (word, after) = match text.strip_prefix('"') {
            Some(text) => text.split_once('"')?,
            None => text.split_once(' ').unwrap_or((text, "")),
        };
        rest = after;
        (!word.is_empty()).then(|| word.to_lowercase())
    };
    let mut all: Vec<usize> = (1..=letters.len()).collect();
    while let Some(it) = word() {
        let (not, it) = if it == "not" { (true, word()?) } else { (false, it) };
        let given = if ["from", "text", "since", "before"].contains(&&*it) { word()? } else { String::new() };
        let is = |n: usize| {
            let letter = &letters[n - 1];
            let read = mail_parser::MessageParser::default().parse(letter.as_bytes());
            let on = read
                .as_ref()
                .and_then(|it| it.date())
                .map(|it| i64::from(it.year) * 10_000 + i64::from(it.month) * 100 + i64::from(it.day));
            let title = |it: &str| it[..1].to_uppercase() + &it[1..];
            let given_day = || {
                let mut all = given.splitn(3, '-');
                day(&format!("{}-{}-{}", all.next()?, title(all.next()?), all.next()?))
            };
            Some(match &*it {
                "all" => true,
                "unseen" => folder != "INBOX" && folder != "all" || n > post.read,
                "from" => {
                    let from = letter.lines().find(|it| it.starts_with("From:")).unwrap_or_default();
                    from.to_lowercase().contains(&given)
                }
                "text" => letter.to_lowercase().contains(&given),
                "since" => on? >= given_day()?,
                "before" => on? < given_day()?,
                _ => return None,
            })
        };
        let mut had = vec![];
        for n in all {
            if is(n)? != not {
                had.push(n);
            }
        }
        all = had;
    }
    Some(all)
}

impl Post {
    fn folder(&self, name: &str) -> Vec<String> {
        match name {
            "Sent Messages" => self.wrote.clone(),
            "Archive" => self.archived.clone(),
            "all" => self.letters.iter().chain(&self.archived).chain(&self.wrote).cloned().collect(),
            _ => self.letters.clone(),
        }
    }
}

fn imap(mut wire: TcpStream, post: &Mutex<Post>) -> io::Result<()> {
    let mut lines = BufReader::new(wire.try_clone()?);
    write!(wire, "* OK Pretend\r\n")?;
    let mut folder = "INBOX".to_owned();
    loop {
        let mut line = String::new();
        if lines.read_line(&mut line)? == 0 {
            return Ok(());
        }
        // Words that come by themselves, after the server said that it waits for them.
        while let Some((before, long)) =
            line.trim_end().strip_suffix('}').filter(|it| it.contains("SEARCH")).and_then(|it| it.rsplit_once('{'))
        {
            let mut words = vec![0; long.parse().unwrap_or(0)];
            let before = before.to_owned();
            write!(wire, "+ go on\r\n")?;
            lines.read_exact(&mut words)?;
            let mut rest = String::new();
            lines.read_line(&mut rest)?;
            line = format!("{before}\"{}\"{rest}", String::from_utf8_lossy(&words));
        }
        let line = line.trim_end();
        let (tag, what) = line.split_once(' ').unwrap_or((line, ""));
        let word = if what.starts_with("LOGIN") { "LOGIN" } else { what };
        lock(post).heard.push(word.into());
        if let Some(rest) = what.strip_prefix("LOGIN ") {
            let good = rest.ends_with(&format!(" \"{}\"", lock(post).password));
            let (says, words) = if good { ("OK", "in") } else { ("NO", "[AUTHENTICATIONFAILED] Invalid credentials") };
            write!(wire, "{tag} {says} {words}\r\n")?;
        } else if let Some(name) = what.strip_prefix("EXAMINE ") {
            folder = name.trim_matches('"').replace("[Gmail]/All Mail", "all");
            let era = if folder == "all" || folder == "Archive" { 8 } else { 7 };
            write!(wire, "* {} EXISTS\r\n* OK [UIDVALIDITY {era}] ok\r\n", lock(post).folder(&folder).len())?;
            write!(wire, "{tag} OK [READ-ONLY] looked\r\n")?;
        } else if what == "CAPABILITY" && !lock(post).marks.is_empty() {
            write!(wire, "* CAPABILITY IMAP4rev1 X-GM-EXT-1\r\n{tag} OK those\r\n")?;
        } else if let Some((which, name)) =
            what.strip_prefix("UID SEARCH UID ").and_then(|it| it.split_once(" X-GM-RAW \"category:"))
        {
            let of = |n: &str| {
                n.parse::<usize>().is_ok_and(|n| {
                    lock(post).marks.iter().any(|it| it.0 == n && name.starts_with(&it.2) && !it.2.is_empty())
                })
            };
            let all: String = which.split(',').filter(|it| of(it)).map(|n| format!(" {n}")).collect();
            write!(wire, "* SEARCH{all}\r\n{tag} OK found\r\n")?;
        } else if let Some(rest) = what.strip_prefix("UID FETCH ").filter(|it| it.ends_with("(UID X-GM-LABELS)")) {
            for number in rest.split(' ').next().unwrap_or_default().split(',') {
                let is = lock(post).marks.iter().any(|it| it.1 && number == it.0.to_string());
                let label = if is { "\"\\\\Important\" \"\\\\Inbox\"" } else { "\"\\\\Inbox\"" };
                write!(wire, "* {number} FETCH (X-GM-LABELS ({label}) UID {number})\r\n")?;
            }
            write!(wire, "{tag} OK fetched\r\n")?;
        } else if what == "UID SEARCH UNSEEN" {
            let all: String = (1..=lock(post).letters.len()).map(|n| format!(" {n}")).collect();
            write!(wire, "* SEARCH{all}\r\n{tag} OK found\r\n")?;
        } else if let Some(rest) = what.strip_prefix("UID SEARCH ").filter(|it| it.contains("ALL")) {
            let rest = rest.strip_prefix("CHARSET UTF-8 ").unwrap_or(rest);
            let all = found(&lock(post), &folder, rest);
            match all {
                Some(all) => {
                    let all: String = all.iter().map(|n| format!(" {n}")).collect();
                    write!(wire, "* SEARCH{all}\r\n{tag} OK found\r\n")?;
                }
                None => write!(wire, "{tag} BAD what\r\n")?,
            }
        } else if let Some(rest) = what.strip_prefix("UID SEARCH ") {
            // Whatever is asked, the last one answers to `n:*`.
            let many = lock(post).folder(&folder).len();
            let from = rest.strip_prefix("UID ").and_then(|it| it.strip_suffix(":*")?.parse().ok()).unwrap_or(1);
            let all: String = (from.min(many.max(1))..=many).map(|n| format!(" {n}")).collect();
            write!(wire, "* SEARCH{all}\r\n{tag} OK found\r\n")?;
        } else if let Some(rest) = what.strip_prefix("UID FETCH ").filter(|it| it.ends_with("(UID FLAGS)")) {
            let read = lock(post).read;
            for number in rest.split(' ').next().unwrap_or_default().split(',') {
                let seen = if number.parse::<usize>().is_ok_and(|n| n <= read) { "\\Seen" } else { "" };
                write!(wire, "* {number} FETCH (FLAGS ({seen}) UID {number})\r\n")?;
            }
            write!(wire, "{tag} OK fetched\r\n")?;
        } else if let Some(rest) = what.strip_prefix("UID FETCH ").filter(|it| it.ends_with("(UID INTERNALDATE)")) {
            for number in rest.split(' ').next().unwrap_or_default().split(',') {
                let at = number.parse::<usize>().unwrap_or(0).wrapping_sub(1);
                let letter = lock(post).folder(&folder).get(at).cloned().unwrap_or_default();
                let day = letter.lines().find_map(|it| it.strip_prefix("Date: ")?.split_once(", ")).map(|it| it.1);
                let day = day.unwrap_or("1 Jan 2026 00:00:00 +0000").replacen(' ', "-", 2);
                write!(wire, "* {number} FETCH (UID {number} INTERNALDATE \"{day}\")\r\n")?;
            }
            write!(wire, "{tag} OK fetched\r\n")?;
        } else if let Some(rest) = what.strip_prefix("UID FETCH ") {
            for number in rest.split(' ').next().unwrap_or_default().split(',') {
                let at = number.parse::<usize>().unwrap_or(0).wrapping_sub(1);
                let letter = lock(post).folder(&folder).get(at).cloned();
                if let Some(it) = letter {
                    write!(wire, "* {number} FETCH (UID {number} BODY[]<0> {{{}}}\r\n{it})\r\n", it.len())?;
                }
            }
            write!(wire, "{tag} OK fetched\r\n")?;
        } else if what.starts_with("LIST") {
            write!(wire, "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n")?;
            if !lock(post).marks.is_empty() {
                write!(wire, "* LIST (\\HasNoChildren \\All) \"/\" \"[Gmail]/All Mail\"\r\n")?;
            } else if !lock(post).archived.is_empty() {
                write!(wire, "* LIST (\\Archive) \"/\" \"Archive\"\r\n")?;
            }
            write!(wire, "* LIST (\\Sent) \"/\" \"Sent Messages\"\r\n{tag} OK listed\r\n")?;
        } else if let Some(rest) = what.strip_prefix("APPEND \"Sent Messages\" (\\Seen) {") {
            let mut letter = vec![0; rest.trim_end_matches('}').parse().unwrap_or(0)];
            write!(wire, "+ go on\r\n")?;
            lines.read_exact(&mut letter)?;
            lines.read_line(&mut String::new())?;
            lock(post).kept.push(String::from_utf8_lossy(&letter).into());
            write!(wire, "{tag} OK kept\r\n")?;
        } else {
            write!(wire, "{tag} BAD what\r\n")?;
        }
    }
}

fn smtp(mut wire: TcpStream, post: &Mutex<Post>) -> io::Result<()> {
    let mut lines = BufReader::new(wire.try_clone()?);
    write!(wire, "220 pretend\r\n")?;
    let mut to = String::new();
    loop {
        let mut line = String::new();
        if lines.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let line = line.trim_end();
        let word = if line.starts_with("AUTH") { "AUTH" } else { line };
        lock(post).heard.push(word.into());
        if line.starts_with("EHLO") {
            write!(wire, "250-pretend\r\n250 AUTH PLAIN\r\n")?;
        } else if line == "DATA" {
            let cut = lock(post).cut;
            if cut == Some(Cut::Before) {
                return Ok(());
            }
            write!(wire, "354 go on\r\n")?;
            let mut letter = format!("{to}\r\n");
            loop {
                let mut line = String::new();
                if lines.read_line(&mut line)? == 0 {
                    return Ok(());
                }
                if line == ".\r\n" {
                    break;
                }
                letter += &line;
            }
            lock(post).sent.push(letter);
            if cut == Some(Cut::After) {
                return Ok(());
            }
            write!(wire, "250 it goes\r\n")?;
        } else {
            if line.starts_with("RCPT") {
                to = line.into();
            }
            write!(wire, "250 ok\r\n")?;
        }
    }
}
