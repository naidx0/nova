//! What a letter is made of, as its mail server says it (`BODYSTRUCTURE`), so that nobody has to bring all of it to know
//! what is attached.

use super::{Came, Fault, Imap, Mailbox, Said, era, no, read};
use serde_json::{Value, json};
use std::{fs, io::Write as _};

/// So many bytes at once. A line of a mail server is no longer than `TOO_LONG`.
const PIECE: usize = 2 << 20;
/// The largest letter, and the largest file in one. Larger ones no mail server takes.
pub(super) const LARGE: usize = 40 << 20;
/// So many files of one letter are named.
const FILES: usize = 40;
/// So many copies of one letter are looked at: one from a list, and one from its writer.
const COPIES: usize = 4;
const TWO: &str = "Another letter calls itself the same, so the files of this one are only in your mailbox.";
/// Parts lie in parts, but nobody writes so deep.
const DEEP: usize = 20;

/// The words of a mail server: `("TEXT" "PLAIN" NIL)`.
#[derive(Debug)]
enum Word {
    Text(String),
    Nothing,
    All(Vec<Word>),
}

impl Word {
    fn text(&self) -> &str {
        if let Self::Text(it) = self { it } else { "" }
    }

    fn all(&self) -> &[Self] {
        if let Self::All(all) = self { all } else { &[] }
    }

    fn is(&self, what: &str) -> bool {
        self.text().eq_ignore_ascii_case(what)
    }
}

/// Reads one word and gives what stands behind it. `pieces`: those that the line gives only by their length.
fn word<'a>(from: &'a str, pieces: &mut std::vec::IntoIter<Vec<u8>>, deep: usize) -> Option<(Word, &'a str)> {
    let from = from.trim_start();
    if let Some(mut rest) = from.strip_prefix('(') {
        let mut all = vec![];
        loop {
            rest = rest.trim_start();
            if let Some(after) = rest.strip_prefix(')') {
                return Some((Word::All(all), after));
            }
            if deep == 0 {
                return None;
            }
            let (one, after) = word(rest, pieces, deep - 1)?;
            all.push(one);
            rest = after;
        }
    }
    if let Some(rest) = from.strip_prefix('"') {
        let (mut text, mut held) = (String::new(), false);
        for (at, c) in rest.char_indices() {
            match c {
                '\\' if !held => held = true,
                '"' if !held => return Some((Word::Text(text), &rest[at + 1..])),
                _ => (text.push(c), held = false).1,
            }
        }
        return None;
    }
    if from.starts_with('{') {
        let (_, rest) = from.split_once('}')?;
        let piece = pieces.next()?;
        return Some((Word::Text(String::from_utf8_lossy(&piece).into()), rest));
    }
    let end = from.find([' ', '(', ')']).unwrap_or(from.len());
    let (text, rest) = from.split_at(end);
    let is = if text.eq_ignore_ascii_case("NIL") { Word::Nothing } else { Word::Text(text.into()) };
    (!text.is_empty()).then_some((is, rest))
}

/// A file of a letter: which part it is, and how large.
#[derive(Debug, PartialEq)]
struct File {
    part: String,
    bytes: u64,
    /// A letter in the letter.
    letter: bool,
    /// The letter is nothing else.
    alone: bool,
}

/// The files among the parts. `part`: the number of this one, as its server counts. `text`: it lies in what belongs to the
/// text.
fn files(it: &Word, part: &str, text: bool, found: &mut Vec<File>) {
    let all = it.all();
    let under = |n: usize| if part.is_empty() { (n + 1).to_string() } else { format!("{part}.{}", n + 1) };
    if matches!(all.first(), Some(Word::All(_))) {
        let parts = all.iter().take_while(|it| matches!(it, Word::All(_)));
        let text = text || all.get(parts.clone().count()).is_some_and(|it| it.is("related"));
        return parts.enumerate().for_each(|(n, it)| files(it, &under(n), text, found));
    }
    let [kind, sub, params, id, _, how, size, ..] = all else { return };
    let named = |all: &Word| {
        let name = |it: &Word| {
            let it = it.text().to_lowercase();
            it.starts_with("name") || it.starts_with("filename")
        };
        all.all().iter().step_by(2).any(name)
    };
    // Where it stands depends on what kind of part it is.
    let place = all[7..]
        .iter()
        .find(|it| ["attachment", "inline"].iter().any(|word| it.all().first().is_some_and(|one| one.is(word))));
    let (away, name) =
        place.map_or((false, false), |it| (it.all()[0].is("attachment"), it.all().get(1).is_some_and(&named)));
    let letter = kind.is("message") && sub.is("rfc822");
    // A picture that stands in the text has a name, too, and one by which the text calls it. A phone gives such a one also
    // to a photo that lies beside the words.
    let shown = text && matches!(id, Word::Text(_)) && !away;
    if away || letter || (name || named(params)) && !shown {
        let size: u64 = size.text().parse().unwrap_or(0);
        let bytes = if how.is("base64") { size / 78 * 57 + size % 78 * 3 / 4 } else { size };
        let alone = part.is_empty();
        found.push(File { part: if alone { "1".into() } else { part.into() }, bytes, letter, alone });
    }
}

fn files_of(said: Vec<Said>) -> Vec<File> {
    let mut found = vec![];
    for it in said {
        let Some((_, rest)) = it.words.split_once("BODYSTRUCTURE ") else { continue };
        if let Some((all, _)) = word(rest, &mut it.pieces.into_iter(), DEEP) {
            files(&all, "", false, &mut found);
        }
    }
    found.truncate(FILES);
    found
}

impl Imap {
    /// The first of these letters that is there, in every folder where it lies, by that and its number. Whoever got a letter
    /// can send another one that calls itself the same, so there can be more than one.
    fn found(&mut self, ids: &[String]) -> Came<Vec<(String, u32)>> {
        let all = self.called("\\all")?;
        let sent = self.sent()?;
        for id in ids.iter().take(super::BY) {
            // One without a name of its own is known by its place.
            if !id.contains('@') {
                let (folder, id) = id.strip_prefix("sent-").map_or((Some("INBOX"), &**id), |id| (sent.as_deref(), id));
                let (Some(folder), Some((then, n))) = (folder, id.split_once('-')) else { continue };
                if let Ok(n) = n.parse()
                    && era(&self.ask(&format!("EXAMINE \"{folder}\""))?) == then
                {
                    return Ok(vec![(folder.into(), n)]);
                }
                continue;
            }
            let places = match &all {
                Some(all) => vec![Some(all.clone())],
                None => vec![Some("INBOX".into()), self.called("\\archive")?, sent.clone()],
            };
            let mut found = vec![];
            for folder in places.into_iter().flatten() {
                self.ask(&format!("EXAMINE \"{folder}\""))?;
                let here = self.search_for(&[("HEADER Message-ID", format!("<{id}>"))])?;
                found.extend(here.into_iter().map(|n| (folder.clone(), n)));
            }
            if !found.is_empty() {
                return Ok(found);
            }
        }
        no("This letter is not in the mailbox any more.")
    }

    /// The same of each copy of the letter. When they differ nobody knows which one the person reads, and it is nothing.
    fn of_each<T: PartialEq>(&mut self, ids: &[String], of: impl Fn(&mut Self, u32) -> Came<T>) -> Came<T> {
        let found = self.found(ids)?;
        let mut first = None;
        for (folder, n) in found.iter().take(COPIES) {
            self.ask(&format!("EXAMINE \"{folder}\""))?;
            let it = of(self, *n)?;
            if first.as_ref().is_some_and(|first| *first != it) {
                return no(TWO);
            }
            first = Some(it);
        }
        first.filter(|_| found.len() <= COPIES).ok_or_else(|| Fault::No(TWO.into()))
    }

    /// All of one part of a letter, piece after piece, or all of the letter when `part` is empty.
    pub(super) fn long(&mut self, letter: u32, part: &str) -> Came<Vec<u8>> {
        let mut all = vec![];
        loop {
            let what = format!("BODY.PEEK[{part}]<{}.{PIECE}>", all.len());
            let Some((_, piece)) = self.pieces(&letter.to_string(), &what)?.pop() else { break };
            let last = piece.len() < PIECE;
            all.extend(piece);
            if last {
                break;
            }
            if all.len() > LARGE {
                return no("This is too large.");
            }
        }
        Ok(all)
    }

    fn head_of(&mut self, letter: u32, it: &File) -> Came<Vec<u8>> {
        // Of one that has no parts the head of the letter is that of the file.
        let what = if it.alone { "HEADER".into() } else { format!("{}.MIME", it.part) };
        let all = self.pieces(&letter.to_string(), &format!("BODY.PEEK[{what}]"))?.pop();
        Ok(all.map(|it| it.1).unwrap_or_default())
    }

    /// What is attached to a letter of the folder that is open: the name of each, how large it is and which part.
    pub(super) fn attached(&mut self, letter: u32) -> Came<Vec<Value>> {
        let all = files_of(self.ask(&format!("UID FETCH {letter} (UID BODYSTRUCTURE)"))?);
        let mut told = vec![];
        for it in all {
            let mut head = self.head_of(letter, &it)?;
            head.extend(b"\r\n\r\n");
            let name = read(&head).and_then(|it| it.attachment_name().map(super::flat)).map(|it| seen(&it));
            let name = name.filter(|it| !it.is_empty());
            let name = name.unwrap_or_else(|| if it.letter { "Letter.eml".into() } else { "File".into() });
            told.push(json!({"name": name, "bytes": it.bytes, "part": it.part}));
        }
        Ok(told)
    }

    /// The file that this part is, as it was before it was sent.
    pub(super) fn file(&mut self, letter: u32, part: &str) -> Came<Vec<u8>> {
        let all = files_of(self.ask(&format!("UID FETCH {letter} (UID BODYSTRUCTURE)"))?);
        let Some(it) = all.into_iter().find(|it| it.part == part) else {
            return no("This file is not there any more.");
        };
        let body = self.long(letter, part)?;
        if it.letter {
            return Ok(body);
        }
        // With its own head it is a letter of one part.
        let mut whole = self.head_of(letter, &it)?;
        whole.truncate(whole.trim_ascii_end().len());
        whole.extend(b"\r\n\r\n");
        whole.extend(body);
        let Some(read) = read(&whole) else { return no("This file cannot be read.") };
        Ok(read.root_part().decoded().into_owned())
    }
}

/// So many letters of a name stand under a letter, the first and the last of them.
const LONG: usize = 160;
const ENDS: usize = 50;

/// Without what turns a name around, hides a part of it or moves it out of sight: "cod.exe" is not to look like something
/// else.
fn seen(name: &str) -> String {
    let hides = |c: char| {
        matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{2800}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
            | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
    };
    let name = name.replace(hides, "").split_whitespace().collect::<Vec<_>>().join(" ");
    let all: Vec<char> = name.chars().collect();
    if all.len() <= LONG {
        return name;
    }
    all[..LONG - ENDS - 1].iter().chain(&['…']).chain(&all[all.len() - ENDS..]).collect()
}

impl Mailbox {
    /// What is attached to the first of these letters that is there.
    pub(super) fn names_files(&mut self, ids: &[String]) -> Came<Value> {
        self.with(|imap| imap.of_each(ids, Imap::attached).map(Value::Array))
    }

    /// Puts a file of it where Nova says, and over nothing that lies there.
    pub(super) fn takes_file(&mut self, ids: &[String], part: &str, to: &str) -> Came<Value> {
        let data = self.with(|imap| imap.of_each(ids, |imap, letter| imap.file(letter, part)))?;
        let written = fs::File::create_new(to).and_then(|mut it| it.write_all(&data));
        written.map_err(|why| Fault::No(format!("The file could not be written: {why}")))?;
        Ok(json!(data.len()))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn found(words: &str, pieces: &[&str]) -> Vec<(String, u64, bool)> {
        let said = Said {
            words: format!("* 1 FETCH (UID 1 BODYSTRUCTURE {words})"),
            pieces: pieces.iter().map(|it| it.as_bytes().to_vec()).collect(),
        };
        files_of(vec![said]).into_iter().map(|it| (it.part, it.bytes, it.letter)).collect()
    }

    #[test]
    fn what_is_attached_is_known_from_what_the_server_says_of_the_parts() {
        let text = r#"("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT" 12 1 NIL NIL NIL)"#;
        let pdf = r#"("APPLICATION" "PDF" ("NAME" "a (1).pdf") NIL NIL "BASE64" 780 NIL ("ATTACHMENT" ("FILENAME" "a (1).pdf")) NIL)"#;
        let logo = r#"("IMAGE" "PNG" ("NAME" "logo.png") "<logo@x>" NIL "BASE64" 78 NIL ("INLINE" ("FILENAME" "logo.png")) NIL)"#;
        let letter = r#"("MESSAGE" "RFC822" NIL NIL NIL "7BIT" 90 ("Mon" "Hello" NIL NIL NIL NIL NIL NIL NIL NIL) ("TEXT" "PLAIN" NIL NIL NIL "7BIT" 1 1) 4 NIL NIL NIL)"#;
        assert_eq!(found(text, &[]), []);
        let all = format!(r#"(({text}{logo} "RELATED" NIL NIL NIL){pdf}{letter} "MIXED" ("BOUNDARY" "x") NIL NIL)"#);
        assert_eq!(found(&all, &[]), [("2".into(), 570, false), ("3".into(), 90, true)]);
        // It is nothing but a file, and its name comes by itself.
        let alone = r#"("APPLICATION" "PDF" ("NAME" {5}) NIL NIL "7BIT" 40 NIL NIL NIL)"#;
        assert_eq!(found(alone, &["a.pdf"]), [("1".into(), 40, false)]);
        for broken in ["(", r#"("TEXT"#, "NIL", "", "((((", &"(".repeat(90_000)] {
            assert_eq!(found(broken, &[]), [], "{}", &broken[..broken.len().min(9)]);
        }
    }
}
