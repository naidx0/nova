//! A letter that the person wrote in Nova goes: to all that it names, with its files. No list of tools has any of this, so
//! no agent finds it, and Nova calls it only for a press of the person.

use super::{Came, Engine, Fault, Imap, Mailbox, PART, STANDARD, Smtp, Uuid, encoded, flat, is_address, no, read};
use mail_parser::{AddressList, DateTime, Message};
use nova_model::wrote::Heads;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Nova itself sends a letter with this.
pub const SENDS: &str = "send_mail";
/// Nova itself asks with this whom a letter names, and brings with that the files that lie in it.
pub const HEADS: &str = "heads_mail";
pub const FILES: &str = "files_mail";
/// A whole letter with 25 MB of files, as they are written in it.
pub(super) const LARGE: usize = 36 << 20;

const TAKES: Duration = Duration::from_secs(120);

#[derive(Deserialize)]
pub(super) struct Goes {
    /// What it is called, without its brackets. With the same name it is the same letter.
    id: String,
    to: Vec<String>,
    #[serde(default)]
    cc: Vec<String>,
    /// These read along, and nobody else hears of it.
    #[serde(default)]
    bcc: Vec<String>,
    #[serde(default)]
    subject: String,
    #[serde(default)]
    text: String,
    /// The letters before it in the same conversation, the one that it answers last.
    #[serde(default)]
    before: Vec<String>,
    #[serde(default)]
    files: Vec<File>,
}

#[derive(Deserialize)]
struct File {
    name: String,
    path: PathBuf,
}

/// `Ada Byron <ada@example.com>`, or the address alone: the name and the address.
fn parted(who: &str) -> (String, String) {
    match who.trim().strip_suffix('>').and_then(|it| it.rsplit_once('<')) {
        Some((name, at)) => {
            let name = name.trim();
            let name = name.strip_prefix('"').and_then(|it| it.strip_suffix('"')).unwrap_or(name);
            (flat(&name.replace("\\\"", "\"").replace("\\\\", "\\")), at.trim().into())
        }
        None => (String::new(), who.trim().into()),
    }
}

/// As it stands in the head of a letter.
fn named(name: &str, at: &str) -> String {
    match name {
        "" => format!("<{at}>"),
        name if name.is_ascii() => format!("\"{}\" <{at}>", name.replace('\\', "\\\\").replace('"', "\\\"")),
        name => format!("{} <{at}>", encoded(name)),
    }
}

/// Each with a comma between them, one on a line.
fn all_of(what: &str, all: &[(String, String)]) -> String {
    if all.is_empty() {
        return String::new();
    }
    let all: Vec<_> = all.iter().map(|(name, at)| named(name, at)).collect();
    format!("{what}: {}\r\n", all.join(",\r\n "))
}

fn wrapped(bytes: &[u8]) -> String {
    let all = STANDARD.encode(bytes);
    let mut lines = String::with_capacity(all.len() + all.len() / 38 + 2);
    for part in all.as_bytes().chunks(76) {
        lines += &String::from_utf8_lossy(part);
        lines += "\r\n";
    }
    lines
}

/// In a word that every program reads, whatever letters are in the name.
fn escaped(name: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._".contains(&b);
    name.bytes().map(|b| if plain(b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

const BASE: &str = "Content-Transfer-Encoding: base64\r\n";

/// Its words, and behind them its files.
fn body(text: &str, files: &[(String, Vec<u8>)]) -> String {
    let words = wrapped(text.replace("\r\n", "\n").replace('\n', "\r\n").as_bytes());
    let words = format!("Content-Type: text/plain; charset=utf-8\r\n{BASE}\r\n{words}");
    if files.is_empty() {
        return words;
    }
    let edge = Uuid::now_v7().simple().to_string();
    let mut all = format!("Content-Type: multipart/mixed; boundary=\"{edge}\"\r\n\r\n--{edge}\r\n{words}");
    for (name, bytes) in files {
        _ = write!(
            all,
            "--{edge}\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment;\r\n filename*=UTF-8''{}\r\n{BASE}\r\n",
            escaped(name)
        );
        all += &wrapped(bytes);
    }
    all + &format!("--{edge}--\r\n")
}

/// Whom a letter names. Some want their answers somewhere else than where they wrote from.
pub(super) fn who_is_in(it: &Message<'_>) -> Heads {
    let (back, wrote) = (addresses(it.reply_to()), addresses(it.from()));
    let sender = wrote.first().cloned().unwrap_or_default();
    let from = if back.is_empty() { wrote } else { back };
    Heads { from, sender, to: addresses(it.to()), cc: addresses(it.cc()), ..Heads::default() }
}

fn addresses(all: Option<AddressList<'_>>) -> Vec<String> {
    let one = |it: mail_parser::Mailbox<'_>| {
        let (name, at) = (flat(it.name().unwrap_or_default()), flat(it.address()?));
        let bare = |c: char| c.is_alphanumeric() || " .-_'&".contains(c) || !c.is_ascii();
        Some(match &*name {
            "" => at,
            name if name.chars().all(bare) => format!("{name} <{at}>"),
            name => format!("\"{}\" <{at}>", name.replace('\\', "\\\\").replace('"', "\\\"")),
        })
    };
    all.into_iter().flat_map(|all| all.mailboxes()).filter_map(one).collect()
}

/// Only a name, on every system, and never a way to another folder.
fn plain(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let safe = |c: char| if c.is_control() || r#"<>:"|?*"#.contains(c) { '-' } else { c };
    let name: String = name.chars().map(safe).collect();
    let name = name.char_indices().rev().nth(79).map_or(&*name, |(at, _)| &name[at..]).trim_matches(['.', ' ']);
    if name.is_empty() { "file".into() } else { name.into() }
}

/// The same name with a number, when there is one like it already. The disk knows which spellings are one name to it.
fn free(name: String, had: &mut HashSet<String>, folder: &Path) -> String {
    let (stem, end) = match name.rfind('.').filter(|at| *at > 0) {
        Some(at) => name.split_at(at),
        None => (&*name, ""),
    };
    let more = (2..).map(|n| format!("{stem} {n}{end}"));
    let new =
        std::iter::once(name.clone()).chain(more).find(|it| had.insert(it.to_lowercase()) && !folder.join(it).exists());
    new.unwrap_or_default()
}

impl Mailbox {
    /// This piece of the letter that has this name, wherever it lies.
    fn piece_of(&mut self, id: &str, what: &str) -> Came<Vec<u8>> {
        let gone = || Fault::No("This email is no longer in its mailbox.".into());
        let found = self.with(|imap| {
            // One without a name of its own is known by its place in the inbox.
            if let Some((then, n)) = id.split_once('-').and_then(|(era, n)| Some((era, n.parse::<u32>().ok()?))) {
                let there = imap.inbox()? == then;
                return Ok(if there { imap.pieces(&n.to_string(), what)?.pop() } else { None });
            }
            for place in ["\\all", "", "\\sent", "\\archive"] {
                let name = if place.is_empty() { Some("INBOX".into()) } else { imap.called(place)? };
                let Some(name) = name else { continue };
                imap.ask(&format!("EXAMINE \"{name}\""))?;
                let found = imap.search_for(&[("HEADER Message-ID", format!("<{id}>"))])?;
                if let Some(n) = found.last()
                    && let Some(it) = imap.pieces(&n.to_string(), what)?.pop()
                {
                    return Ok(Some(it));
                }
            }
            Ok(None)
        })?;
        found.map(|it| it.1).ok_or_else(gone)
    }

    /// Whom it names, about what it is, and which letters come before an answer to it.
    pub(super) fn heads(&mut self, id: &str) -> Came<Value> {
        let head = self.piece_of(id, "BODY.PEEK[HEADER]")?;
        let Some(it) = read(&head) else { return no("Couldn't read this email.") };
        let Heads { from, sender, to, cc, .. } = who_is_in(&it);
        let all = |all: Option<mail_parser::TextList<'_>>| -> Vec<String> {
            all.into_iter().flat_map(|all| all.iter().map(flat).collect::<Vec<_>>()).collect()
        };
        let mut before = all(it.references());
        if before.is_empty() {
            before = all(it.in_reply_to());
        }
        before.extend(it.message_id().map(flat));
        Ok(json!({
            "from": from, "sender": sender, "to": to, "cc": cc, "before": before,
            "subject": flat(it.subject().unwrap_or_default()), "date": it.date().map(|it| it.to_rfc822()).unwrap_or_default(),
        }))
    }

    /// The files that lie in it are put into this folder, beside those that the person chose.
    pub(super) fn files(&mut self, id: &str, folder: &Path) -> Came<Value> {
        let letter = self.piece_of(id, &format!("BODY.PEEK[]<0.{LARGE}>"))?;
        if letter.len() >= LARGE {
            return no("Its attachments are too large to forward.");
        }
        let Some(letter) = read(&letter) else { return no("Couldn't read this email.") };
        let kept = |why: std::io::Error| Fault::No(format!("Couldn't save its attachments: {why}"));
        let lies = fs::read_dir(folder).into_iter().flatten().flatten();
        let mut had: HashSet<_> = lies.map(|it| it.file_name().to_string_lossy().to_lowercase()).collect();
        let (mut all, mut nameless) = (vec![], 0);
        for part in letter.attachments() {
            // What only stands in the letter as a picture of it has no name.
            let Some(name) = part.attachment_name() else {
                nameless += usize::from(part.content_id().is_none());
                continue;
            };
            let name = free(plain(name), &mut had, folder);
            let (path, bytes) = (folder.join(&name), part.decoded());
            fs::create_dir_all(folder).map_err(kept)?;
            fs::write(&path, &*bytes).map_err(kept)?;
            all.push(json!({"name": name, "path": path, "size": bytes.len()}));
        }
        // The Inbox has only so much of a letter, and its words can go on after that.
        let cut = letter.text_body().next().is_some_and(|it| it.offset_end() as usize > PART);
        Ok(json!({"files": all, "nameless": nameless, "cut": cut}))
    }

    /// `Lost` only when it may have left.
    pub(super) fn sends(&mut self, given: &Value) -> Came<Value> {
        let Ok(it) = Goes::deserialize(given) else { return no("This isn't an email.") };
        let [to, cc, bcc] = [&it.to, &it.cc, &it.bcc].map(|all| all.iter().map(|it| parted(it)).collect::<Vec<_>>());
        let everyone: Vec<_> = [&to, &cc, &bcc].into_iter().flatten().map(|it| it.1.clone()).collect();
        if everyone.is_empty() {
            return no("Add a recipient.");
        }
        if let Some(wrong) = everyone.iter().find(|it| !is_address(it)) {
            return no(format!("{} isn't an email address.", flat(wrong)));
        }
        let mut files = vec![];
        for File { name, path } in &it.files {
            let bytes = fs::read(path).map_err(|_| Fault::No(format!("{} can no longer be read.", flat(name))))?;
            files.push((flat(name), bytes));
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let mut head = format!("From: <{}>\r\n", self.address) + &all_of("To", &to) + &all_of("Cc", &cc);
        _ = write!(head, "Subject: {}\r\n", encoded(&flat(&it.subject)));
        _ = write!(head, "Date: {}\r\n", DateTime::from_timestamp(now.cast_signed()).to_rfc822());
        let bare = |id: &String| flat(id).replace(['<', '>', ' '], "");
        _ = write!(head, "Message-ID: <{}>\r\n", bare(&it.id));
        let before: Vec<_> = it.before.iter().map(bare).filter(|it| it.contains('@')).collect();
        if let Some(last) = before.last() {
            let all: Vec<_> = before.iter().rev().take(20).rev().map(|it| format!("<{it}>")).collect();
            _ = write!(head, "In-Reply-To: <{last}>\r\nReferences: {}\r\n", all.join("\r\n "));
        }
        head += "MIME-Version: 1.0\r\n";
        let body = body(&it.text, &files);
        self.delivers(&everyone, &format!("{head}{body}"))?;
        // The person finds there who read along.
        self.keeps(&format!("{}{head}{body}", all_of("Bcc", &bcc)));
        Ok(json!("It was sent."))
    }

    /// To each of them or to nobody. `Lost` only when it may have left.
    pub(super) fn delivers(&mut self, to: &[String], letter: &str) -> Came<()> {
        let before = |fault: Fault| Fault::No(fault.words());
        let mut smtp = Smtp::open(self).map_err(before)?;
        smtp.say(&format!("MAIL FROM:<{}>", self.address)).map_err(before)?;
        for one in to {
            smtp.say(&format!("RCPT TO:<{one}>"))
                .map_err(|fault| Fault::No(format!("Can't send to {one}. {}", fault.words())))?;
        }
        smtp.say("DATA").map_err(before)?;
        // A large one is looked through there before anybody says that it was taken.
        _ = smtp.1.set_read_timeout(Some(TAKES));
        // Nothing in it begins with a dot: the head is ours, and the body is base64.
        smtp.say(&format!("{letter}."))?;
        _ = smtp.say("QUIT");
        Ok(())
    }

    /// Among what was sent. Gmail does that by itself.
    pub(super) fn keeps(&mut self, letter: &str) {
        if !self.imap.contains(".gmail.") {
            _ = self.with(|imap: &mut Imap| imap.keep(letter));
        }
    }
}
