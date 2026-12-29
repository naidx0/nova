//! What lies on this computer, read without changing it: what was said in meetings, as the programs for that write it
//! down, and what the program Messages of a Mac has.

use crate::{Came, LONG, cut};
use nova_model::Ms;
use rusqlite::{Connection, OpenFlags, params};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

const FILES: usize = 5_000;
const LARGE: u64 = 8 << 20;
const DEEP: usize = 6;
/// What one says without a break is one message up to here.
const TURN: usize = 1_500;

/// Every file in there that can be a meeting, with when it was written. No link is followed.
pub fn meetings(folder: &Path) -> std::io::Result<Vec<(PathBuf, Ms)>> {
    let mut all = vec![];
    let mut open = vec![(folder.to_owned(), 0)];
    while let Some((at, deep)) = open.pop() {
        let there = match fs::read_dir(&at) {
            Ok(there) => there,
            Err(e) if deep == 0 => return Err(e),
            Err(_) => continue,
        };
        for it in there.flatten() {
            let Ok(kind) = it.file_type() else { continue };
            let hidden = it.file_name().to_string_lossy().starts_with('.');
            if kind.is_dir() && deep < DEEP && !hidden {
                open.push((it.path(), deep + 1));
            }
            let path = it.path();
            let end = path.extension().map(|it| it.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !kind.is_file() || hidden || !matches!(&*end, "vtt" | "srt" | "txt" | "md") || all.len() == FILES {
                continue;
            }
            let Ok(about) = it.metadata() else { continue };
            let written = about.modified().ok().and_then(|it| it.duration_since(UNIX_EPOCH).ok()).unwrap_or_default();
            if about.len() <= LARGE {
                all.push((path, written.as_millis() as Ms));
            }
        }
    }
    all.sort();
    Ok(all)
}

/// `00:01:02.500`, `01:02,500`
fn clock(text: &str) -> Option<Ms> {
    let (whole, part) = text.trim().split_once(['.', ','])?;
    let mut seconds = 0;
    for it in whole.split(':') {
        seconds = seconds * 60 + it.parse::<Ms>().ok()?;
    }
    Some(seconds * 1000 + part.get(..3).unwrap_or(part).parse::<Ms>().ok()?)
}

/// `Ada Lovelace: We ship on Friday.` A sentence with a colon is no name.
fn speaker(line: &str) -> Option<(&str, &str)> {
    let (name, says) = line.split_once(": ")?;
    let name = name.trim().trim_matches('*').trim();
    let words = name.split_whitespace().count();
    let large = |word: &str| {
        matches!(word, "von" | "van" | "de" | "der" | "la" | "di")
            || word.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
    };
    let fine = (1..=4).contains(&words) && name.len() < 48 && name.split_whitespace().all(large);
    (fine && !name.contains(['.', ',', '?', '/', '#', '['])).then(|| (name, says.trim().trim_start_matches('*').trim()))
}

/// One file as one talk, each turn of a speaker a message. `written`: the end of it.
pub fn meeting(folder: &Path, file: &Path, written: Ms, text: &str) -> Vec<Came> {
    let talk = file.strip_prefix(folder).unwrap_or(file).to_string_lossy().replace('\\', "/");
    let name = file.file_stem().unwrap_or_default().to_string_lossy();
    let title = text
        .lines()
        .find_map(|it| it.strip_prefix("# "))
        .map_or_else(|| name.replace(['_', '-'], " "), |it| it.trim().to_owned());
    let timed = matches!(file.extension().and_then(|it| it.to_str()), Some("vtt" | "srt" | "VTT" | "SRT"));
    let mut turns: Vec<(Option<Ms>, String, String)> = vec![];
    let mut at = None;
    let mut skips = false;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if timed {
            if line.is_empty() {
                skips = false;
                continue;
            }
            if let Some((begins, _)) = line.split_once("-->") {
                at = clock(begins);
                continue;
            }
            if line.starts_with("NOTE") || line == "STYLE" || line == "REGION" {
                skips = true;
            }
            if skips || line.starts_with("WEBVTT") || line.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
        }
        if line.is_empty() || line.starts_with("# ") {
            continue;
        }
        // `<v Ada>We ship.</v>`
        let voice = line.strip_prefix("<v").and_then(|it| it.split_once('>')).map(|(who, says)| {
            let who = who.trim_start_matches(|c: char| c != ' ').trim();
            (who.to_owned(), says.replace("</v>", "").trim().to_owned())
        });
        let said = voice.or_else(|| speaker(line).map(|(who, says)| (who.to_owned(), says.to_owned())));
        let (who, says) = said.unwrap_or_else(|| (String::new(), line.to_owned()));
        match turns.last_mut() {
            Some(last) if (who.is_empty() || last.1 == who) && last.2.len() + says.len() < TURN => {
                last.2 += "\n";
                last.2 += &says;
            }
            last => {
                let who = if who.is_empty() { last.map(|it| it.1.clone()).unwrap_or_default() } else { who };
                turns.push((at, who, says));
            }
        }
    }
    let ends = turns.iter().rev().find_map(|it| it.0).unwrap_or(turns.len() as Ms);
    let one = |(n, (at, who, says)): (usize, (Option<Ms>, String, String))| Came {
        ext: format!("{talk}#{n}"),
        talk: talk.clone(),
        title: title.clone(),
        handle: who.clone(),
        name: who,
        at: written - ends + at.unwrap_or(n as Ms),
        text: says,
        // Nobody asks the person anything in there any more.
        seen: true,
        ..Came::default()
    };
    turns.into_iter().enumerate().map(one).collect()
}

/// Seconds from 1970 to 2001, from which Apple counts.
const APPLE: Ms = 978_307_200;

/// The words in what Messages keeps in place of them. Apple says nowhere how that is written: after the name of the
/// class comes a plus, how long it is, and the words.
fn body(all: &[u8]) -> Option<String> {
    let name = b"NSString";
    let at = all.windows(name.len()).position(|it| it == name)? + name.len();
    let rest = &all[at..];
    let plus = rest.iter().take(12).position(|it| *it == b'+')? + 1;
    let (long, begins) = match rest.get(plus)? {
        0x81 => (usize::from(u16::from_le_bytes(rest.get(plus + 1..plus + 3)?.try_into().ok()?)), plus + 3),
        0x82 => (u32::from_le_bytes(rest.get(plus + 1..plus + 5)?.try_into().ok()?) as usize, plus + 5),
        long @ 0..=0x7f => (usize::from(*long), plus + 1),
        _ => return None,
    };
    String::from_utf8(rest.get(begins..begins.checked_add(long)?)?.to_vec()).ok()
}

/// What came after this row, the oldest first, at most `most`, and up to which row that is. Nothing is written there.
pub fn messages(file: &Path, after: i64, since: Ms, most: usize) -> rusqlite::Result<(Vec<Came>, i64)> {
    let db = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    db.busy_timeout(Duration::from_secs(2))?;
    let mut all = db.prepare(
        "SELECT m.ROWID, m.guid, m.text, m.attributedBody, m.is_from_me, m.date, m.is_read, coalesce(h.id, ''),
                coalesce(c.guid, 'with ' || coalesce(h.id, '')), coalesce(c.display_name, ''), coalesce(c.chat_identifier, h.id, '')
         FROM message m LEFT JOIN handle h ON h.ROWID = m.handle_id
         LEFT JOIN chat_message_join j ON j.message_id = m.ROWID LEFT JOIN chat c ON c.ROWID = j.chat_id
         WHERE m.ROWID > ?1 AND m.associated_message_type = 0 GROUP BY m.ROWID ORDER BY m.ROWID LIMIT ?2",
    )?;
    let mut rows = all.query(params![after, most as i64])?;
    let (mut came, mut last) = (vec![], after);
    while let Some(row) = rows.next()? {
        last = row.get(0)?;
        let text: Option<String> = row.get(2)?;
        let whole: Option<Vec<u8>> = row.get(3)?;
        let text = text.filter(|it| !it.trim().is_empty()).or_else(|| body(&whole?)).unwrap_or_default();
        // Where a picture was stands this letter.
        let text = text.replace('\u{fffc}', "").trim().to_owned();
        let date: i64 = row.get(5)?;
        // Before macOS 10.13 it counted seconds.
        let at = if date > 1_000_000_000_000 { date / 1_000_000 } else { date * 1000 } + APPLE * 1000;
        if text.is_empty() || at < since {
            continue;
        }
        let (handle, name, chat): (String, String, String) = (row.get(7)?, row.get(9)?, row.get(10)?);
        let mine: bool = row.get(4)?;
        came.push(Came {
            ext: row.get(1)?,
            talk: row.get(8)?,
            title: if name.is_empty() { chat } else { name },
            handle: if mine { String::new() } else { handle },
            mine,
            at,
            text: cut(&text, LONG).to_owned(),
            seen: mine || row.get(6)?,
            ..Came::default()
        });
    }
    Ok((came, last))
}
