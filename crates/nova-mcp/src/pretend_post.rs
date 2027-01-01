//! A pretend mail server for tests, on this computer only: just enough of IMAP and SMTP for one mailbox.

use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::Duration,
};

#[derive(Default)]
struct Post {
    password: String,
    letters: Vec<String>,
    /// While this stays, a number in the inbox means the same letter.
    era: u32,
    /// What they have put away. Gmail has a place where all of it is, and others have one for this alone.
    archived: Vec<String>,
    /// What the person wrote.
    wrote: Vec<String>,
    /// So many of the first ones they have read.
    read: usize,
    /// Which of the inbox were marked since, as read or not.
    marked: std::collections::BTreeMap<usize, bool>,
    /// Nobody can reach it.
    away: bool,
    /// It does not know how to say by itself that something came.
    silent: bool,
    /// It is Gmail: its number, whether it is important there, and in which category it lies.
    marks: Vec<(usize, bool, String)>,
    /// Which conversation a letter is in, by something that stands in it.
    threads: Vec<(String, u64)>,
    /// Every line that came, without the password.
    heard: Vec<String>,
    sent: Vec<String>,
    kept: Vec<String>,
    /// The connection ends when a letter is to be sent: before its words, or after them.
    cut: Option<Cut>,
    /// Nobody lives there.
    refuses: Vec<String>,
    /// So long it thinks about a letter before it takes it.
    thinks: Duration,
    /// So long it takes over each line that one says to the mailbox.
    slow: Duration,
    /// It says nothing of the head of a letter until it may.
    holds: bool,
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
        let post = Arc::new(Mutex::new(Post { password: password.into(), letters, era: 7, ..Post::default() }));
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

    /// The inbox is built anew with these letters. In a new era its numbers mean others from now on, and 0 is none.
    pub fn begins_anew(&self, era: u32, letters: &[&str]) {
        let mut post = self.post();
        post.letters = letters.iter().map(|it| it.replace('\n', "\r\n")).collect();
        post.era = era;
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

    /// They have read this one somewhere else.
    pub fn reads_one(&self, number: usize) {
        self.post().marked.insert(number, true);
    }

    /// It only answers, and never says anything by itself.
    pub fn is_silent(&self) {
        self.post().silent = true;
    }

    /// The numbers of those in the inbox that are read.
    pub fn is_read(&self) -> Vec<usize> {
        let post = self.post();
        (1..=post.letters.len()).filter(|n| post.has_read(*n)).collect()
    }

    /// Every line that would change something in the mailbox.
    pub fn changes(&self) -> Vec<String> {
        const CHANGE: [&str; 9] = ["STORE", "MOVE", "COPY", "EXPUNGE", "CLOSE", "DELETE", "RENAME", "CREATE", "APPEND"];
        let mut all = self.heard();
        all.retain(|line| CHANGE.iter().any(|it| line.split(' ').any(|word| word == *it)));
        all
    }

    /// From now on the line to it is cut, or it is there again.
    pub fn goes_away(&self, away: bool) {
        self.post().away = away;
    }

    /// It is Gmail from now on, which says this of the letter with this number, from one on.
    pub fn marks(&self, number: usize, important: bool, category: &str) {
        self.post().marks.push((number, important, category.into()));
    }

    /// It is Gmail, which has the letter with these words in the conversation with this number.
    pub fn thread(&self, words: &str, number: u64) {
        self.post().threads.push((words.into(), number));
    }

    pub fn password(&self, password: &str) {
        self.post().password = password.into();
    }

    pub fn cut(&self, cut: Option<Cut>) {
        self.post().cut = cut;
    }

    pub fn thinks(&self, long: Duration) {
        self.post().thinks = long;
    }

    /// So long it takes over each line that one says to the mailbox.
    pub fn is_slow(&self, long: Duration) {
        self.post().slow = long;
    }

    pub fn holds(&self, holds: bool) {
        self.post().holds = holds;
    }

    /// Whoever writes to this address hears that nobody lives there.
    pub fn refuses(&self, address: &str) {
        self.post().refuses.push(address.into());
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
            // As a real one reads it: what stands behind a stroke is a letter like any other.
            Some(text) => {
                let ends = text.char_indices().scan(false, |held, (at, it)| {
                    let ends = it == '"' && !*held;
                    *held = it == '\\' && !*held;
                    Some((at, ends))
                });
                let at = ends.filter(|it| it.1).map(|it| it.0).next()?;
                (&text[..at], &text[at + 1..])
            }
            None => text.split_once(' ').unwrap_or((text, "")),
        };
        rest = after;
        (!word.is_empty()).then(|| word.replace("\\\"", "\"").replace("\\\\", "\\").to_lowercase())
    };
    let mut all: Vec<usize> = (1..=letters.len()).collect();
    while let Some(it) = word() {
        let had = fits(post, folder, &letters, it, &mut word, &day)?;
        all.retain(|n| had.contains(n));
    }
    Some(all)
}

/// Those of which one thing is so that is looked for, and nothing when it is one that no mail server knows.
fn fits(
    post: &Post,
    folder: &str,
    letters: &[String],
    it: String,
    word: &mut dyn FnMut() -> Option<String>,
    day: &dyn Fn(&str) -> Option<i64>,
) -> Option<Vec<usize>> {
    let all = 1..=letters.len();
    if it == "not" {
        let next = word()?;
        let had = fits(post, folder, letters, next, word, day)?;
        return Some(all.filter(|n| !had.contains(n)).collect());
    }
    if it == "or" {
        let mut had = vec![];
        for _ in 0..2 {
            let next = word()?;
            had.extend(fits(post, folder, letters, next, word, day)?);
        }
        return Some(all.filter(|n| had.contains(n)).collect());
    }
    let head = if it == "header" { word()? + ":" } else { String::new() };
    let given = match &*it {
        "from" | "text" | "since" | "before" | "header" | "x-gm-thrid" => word()?,
        _ => String::new(),
    };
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
            "unseen" => folder != "INBOX" && folder != "all" || !post.has_read(n),
            "seen" => folder == "INBOX" && post.has_read(n),
            "header" => {
                let of = |it: &str| it.to_lowercase().starts_with(&head) && it.to_lowercase().contains(&given);
                letter.lines().take_while(|it| !it.is_empty()).any(of)
            }
            "x-gm-thrid" => post.is_gmail() && post.thread(letter).to_string() == given,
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
        if is(n)? {
            had.push(n);
        }
    }
    Some(had)
}

impl Post {
    fn is_gmail(&self) -> bool {
        !self.marks.is_empty() || !self.threads.is_empty()
    }

    /// One of which nothing was said is in a conversation of its own.
    fn thread(&self, letter: &str) -> u64 {
        let own = || {
            let mut hash = DefaultHasher::new();
            letter.hash(&mut hash);
            hash.finish()
        };
        self.threads.iter().find(|it| letter.contains(&it.0)).map_or_else(own, |it| it.1)
    }

    fn has_read(&self, n: usize) -> bool {
        self.marked.get(&n).copied().unwrap_or(n <= self.read)
    }

    fn folder(&self, name: &str) -> Vec<String> {
        match name {
            "Sent Messages" => self.wrote.clone(),
            "Archive" => self.archived.clone(),
            "all" => self.letters.iter().chain(&self.archived).chain(&self.wrote).cloned().collect(),
            _ => self.letters.clone(),
        }
    }
}

/// What a mail server says of the parts of a letter.
fn structure(part: &mail_parser::MessagePart<'_>) -> String {
    let quoted = |it: &str| format!("\"{}\"", it.replace('\\', "\\\\").replace('"', "\\\""));
    let (kind, sub) = part.content_type().map_or(("text".into(), "plain".into()), |it| {
        (it.ctype().to_owned(), it.subtype().unwrap_or_default().to_owned())
    });
    if part.is_multipart() {
        let all: String = part.children().map(|it| structure(&it)).collect();
        return format!("({all} {} NIL NIL NIL)", quoted(&sub));
    }
    let id = part.content_id().map_or("NIL".into(), |it| quoted(&format!("<{it}>")));
    let how = quoted(part.content_transfer_encoding().unwrap_or("7BIT"));
    let size = part.raw_body().len();
    let place = part.content_disposition().map_or("NIL".into(), |it| {
        let name = part.attachment_name().map_or("NIL".into(), |it| format!("(\"FILENAME\" {})", quoted(it)));
        format!("({} {name})", quoted(it.ctype()))
    });
    let more = if kind == "text" { " 1" } else { "" };
    format!("({} {} NIL {id} NIL {how} {size}{more} NIL {place} NIL)", quoted(&kind), quoted(&sub))
}

/// These bytes of a letter, as `BODY[...]` names them.
fn section(letter: &str, what: &str) -> Vec<u8> {
    let Some(read) = mail_parser::MessageParser::default().parse(letter.as_bytes()) else { return vec![] };
    let root = read.root_part();
    let (path, head) = match what {
        "" => return letter.into(),
        "HEADER" => return root.raw_headers().into(),
        what => what.strip_suffix(".MIME").map_or((what, false), |it| (it, true)),
    };
    let mut at = root;
    for n in path.split('.') {
        if !at.is_multipart() {
            continue;
        }
        let Some(next) = n.parse::<usize>().ok().and_then(|n| at.children().nth(n.checked_sub(1)?)) else {
            return vec![];
        };
        at = next;
    }
    if head { at.raw_headers().into() } else { at.raw_body().into() }
}

fn imap(mut wire: TcpStream, post: &Mutex<Post>) -> io::Result<()> {
    let mut lines = BufReader::new(wire.try_clone()?);
    write!(wire, "* OK Pretend\r\n")?;
    let (mut folder, mut may) = ("INBOX".to_owned(), false);
    loop {
        let mut line = String::new();
        if lines.read_line(&mut line)? == 0 || lock(post).away {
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
        let slow = lock(post).slow;
        thread::sleep(slow);
        if let Some(rest) = what.strip_prefix("LOGIN ") {
            let good = rest.ends_with(&format!(" \"{}\"", lock(post).password));
            let (says, words) = if good { ("OK", "in") } else { ("NO", "[AUTHENTICATIONFAILED] Invalid credentials") };
            write!(wire, "{tag} {says} {words}\r\n")?;
        } else if what == "SELECT INBOX" {
            (folder, may) = ("INBOX".into(), true);
            let many = lock(post).letters.len();
            let era = lock(post).era;
            write!(wire, "* {many} EXISTS\r\n* OK [UIDVALIDITY {era}] ok\r\n{tag} OK [READ-WRITE] open\r\n")?;
        } else if let Some((which, how)) = what.strip_prefix("UID STORE ").and_then(|it| it.split_once(' ')) {
            let seen = match how {
                "+FLAGS.SILENT (\\Seen)" => Some(true),
                "-FLAGS.SILENT (\\Seen)" => Some(false),
                _ => None,
            };
            let Some(seen) = seen.filter(|_| may) else {
                write!(wire, "{tag} NO only to look at\r\n")?;
                continue;
            };
            lock(post).marked.extend(which.split(',').filter_map(|n| Some((n.parse().ok()?, seen))));
            write!(wire, "{tag} OK stored\r\n")?;
        } else if let Some((was, n)) = what
            .strip_prefix("UID SEARCH ")
            .and_then(|it| it.split_once(" UID "))
            .filter(|it| ["SEEN", "UNSEEN"].contains(&it.0))
        {
            let n: usize = n.parse().unwrap_or(0);
            let is = {
                let post = lock(post);
                (1..=post.letters.len()).contains(&n) && post.has_read(n) == (was == "SEEN")
            };
            write!(wire, "* SEARCH{}\r\n{tag} OK found\r\n", if is { format!(" {n}") } else { String::new() })?;
        } else if let Some(name) = what.strip_prefix("EXAMINE ") {
            may = false;
            folder = name.trim_matches('"').replace("[Gmail]/All Mail", "all");
            let era = if folder == "all" || folder == "Archive" { 8 } else { lock(post).era };
            write!(wire, "* {} EXISTS\r\n* OK [UIDVALIDITY {era}] ok\r\n", lock(post).folder(&folder).len())?;
            write!(wire, "{tag} OK [READ-ONLY] looked\r\n")?;
        } else if what == "CAPABILITY" {
            let more = {
                let post = lock(post);
                [(" IDLE", !post.silent), (" X-GM-EXT-1", post.is_gmail())]
            };
            let more: String = more.iter().filter(|it| it.1).map(|it| it.0).collect();
            write!(wire, "* CAPABILITY IMAP4rev1{more}\r\n{tag} OK those\r\n")?;
        } else if what == "IDLE" && !lock(post).silent {
            write!(wire, "+ idling\r\n")?;
            // On Windows only the handle that is read keeps to it, and not another one of the same line.
            lines.get_ref().set_read_timeout(Some(Duration::from_millis(10)))?;
            let is = || {
                let post = lock(post);
                (post.letters.len(), post.marked.clone())
            };
            let mut had = is();
            let mut ends = String::new();
            while !ends.ends_with('\n') {
                match lines.read_line(&mut ends) {
                    Ok(0) => return Ok(()),
                    Ok(_) => break,
                    Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
                    Err(e) => return Err(e),
                }
                if lock(post).away {
                    return Ok(());
                }
                let now = is();
                if now.0 != had.0 {
                    write!(wire, "* {} EXISTS\r\n", now.0)?;
                }
                if now.1 != had.1 {
                    write!(wire, "* 1 FETCH (FLAGS (\\Seen))\r\n")?;
                }
                had = now;
            }
            lines.get_ref().set_read_timeout(None)?;
            write!(wire, "{tag} OK done\r\n")?;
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
        } else if let Some((which, asks)) = what
            .strip_prefix("UID FETCH ")
            .and_then(|it| it.split_once(' '))
            .filter(|it| it.1.starts_with("(UID X-GM-"))
        {
            for number in which.split(',') {
                let post = lock(post);
                let at = number.parse::<usize>().unwrap_or(0).wrapping_sub(1);
                let letter = post.folder(&folder).get(at).cloned().unwrap_or_default();
                let mut says = String::new();
                if asks.contains("X-GM-THRID") && post.is_gmail() {
                    says += &format!("X-GM-THRID {} ", post.thread(&letter));
                }
                if asks.contains("X-GM-LABELS") {
                    let important = folder != "Sent Messages" && post.marks.iter().any(|it| it.1 && at + 1 == it.0);
                    let labels = [("\"\\\\Important\" ", important), ("\"\\\\Sent\" ", post.wrote.contains(&letter))];
                    let labels: String = labels.iter().filter(|it| it.1).map(|it| it.0).collect();
                    says += &format!("X-GM-LABELS ({labels}\"\\\\Inbox\") ");
                }
                drop(post);
                write!(wire, "* {number} FETCH ({says}UID {number})\r\n")?;
            }
            write!(wire, "{tag} OK fetched\r\n")?;
        } else if what == "UID SEARCH UNSEEN" {
            let post = lock(post);
            let unread = (1..=post.letters.len()).filter(|n| post.marked.get(n) != Some(&true));
            let all: String = unread.map(|n| format!(" {n}")).collect();
            drop(post);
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
            for number in rest.split(' ').next().unwrap_or_default().split(',') {
                let seen = if number.parse::<usize>().is_ok_and(|n| lock(post).has_read(n)) { "\\Seen" } else { "" };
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
        } else if let Some(which) = what
            .strip_prefix("UID FETCH ")
            .and_then(|it| it.strip_suffix(" (UID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID REFERENCES IN-REPLY-TO)])"))
        {
            for number in which.split(',') {
                let at = number.parse::<usize>().unwrap_or(0).wrapping_sub(1);
                let letter = lock(post).folder(&folder).get(at).cloned().unwrap_or_default();
                let asked =
                    |it: &&str| ["Message-ID:", "References:", "In-Reply-To:"].iter().any(|a| it.starts_with(a));
                let head = letter.lines().take_while(|it| !it.is_empty()).filter(asked);
                let head: String = head.map(|it| format!("{it}\r\n")).chain(["\r\n".into()]).collect();
                let what = "BODY[HEADER.FIELDS (MESSAGE-ID REFERENCES IN-REPLY-TO)]";
                write!(wire, "* {number} FETCH (UID {number} {what} {{{}}}\r\n{head})\r\n", head.len())?;
            }
            write!(wire, "{tag} OK fetched\r\n")?;
        } else if let Some(number) =
            what.strip_prefix("UID FETCH ").and_then(|it| it.strip_suffix(" (UID BODYSTRUCTURE)"))
        {
            let letter = lock(post).folder(&folder).get(number.parse::<usize>().unwrap_or(0).wrapping_sub(1)).cloned();
            let read = letter.as_ref().and_then(|it| mail_parser::MessageParser::default().parse(it.as_bytes()));
            if let Some(it) = read {
                write!(wire, "* {number} FETCH (UID {number} BODYSTRUCTURE {})\r\n", structure(&it.root_part()))?;
            }
            write!(wire, "{tag} OK fetched\r\n")?;
        } else if let Some((number, section, from, many)) = what.strip_prefix("UID FETCH ").and_then(|it| {
            let (number, rest) = it.split_once(" (UID BODY.PEEK[")?;
            let (section, rest) = rest.strip_suffix(')')?.split_once(']')?;
            let part = rest.strip_prefix('<').and_then(|it| it.strip_suffix('>')?.split_once('.'));
            // All of several letters from their beginning goes as below.
            if section.is_empty() && part.is_none_or(|it| it.0 == "0" && it.1 != "2097152") {
                return None;
            }
            let (from, many) =
                part.map_or((0, usize::MAX), |it| (it.0.parse().unwrap_or(0), it.1.parse().unwrap_or(0)));
            Some((number, section, from, many))
        }) {
            while section == "HEADER" && lock(post).holds {
                thread::sleep(Duration::from_millis(5));
            }
            let letter = lock(post).folder(&folder).get(number.parse::<usize>().unwrap_or(0).wrapping_sub(1)).cloned();
            if let Some(it) = letter {
                let all = self::section(&it, section);
                let piece = &all[from.min(all.len())..from.saturating_add(many).min(all.len())];
                write!(wire, "* {number} FETCH (UID {number} BODY[{section}] {{{}}}\r\n", piece.len())?;
                wire.write_all(piece)?;
                write!(wire, ")\r\n")?;
            }
            write!(wire, "{tag} OK fetched\r\n")?;
        } else if let Some(rest) = what.strip_prefix("UID FETCH ") {
            while rest.contains("PEEK[HEADER]") && lock(post).holds {
                thread::sleep(Duration::from_millis(5));
            }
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
            if lock(post).is_gmail() {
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
            let mut letter = std::mem::take(&mut to);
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
            let thinks = lock(post).thinks;
            thread::sleep(thinks);
            lock(post).sent.push(letter);
            if cut == Some(Cut::After) {
                return Ok(());
            }
            write!(wire, "250 it goes\r\n")?;
        } else {
            if line.starts_with("MAIL") {
                to.clear();
            }
            if line.starts_with("RCPT") {
                if lock(post).refuses.iter().any(|it| line.contains(&**it)) {
                    write!(wire, "550 nobody lives there\r\n")?;
                    continue;
                }
                to += &format!("{line}\r\n");
            }
            write!(wire, "250 ok\r\n")?;
        }
    }
}
