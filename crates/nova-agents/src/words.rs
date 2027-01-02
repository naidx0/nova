//! What an agent did, in few words. And what keeps odd text from doing harm.

use base64::Engine;
use memchr::{memchr2, memmem};
use nova_model::{Changes, INKED, Ink, Proven, Rights, Step, StepState, Tool, files};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::VecDeque,
    fmt::Write,
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

/// Why a request got no answer, in two or three words of ours. What a program says of it can be long, and an address or a
/// name can stand in it. Nothing where that does not say it. `status`: what the server answered, where the program tells.
pub(crate) fn no_answer(status: Option<u64>, said: &str) -> &'static str {
    let said = said.to_lowercase();
    let has = |all: &[&str]| all.iter().any(|it| said.contains(it));
    let status = status.or_else(|| answered(&said));
    match status {
        _ if has(&["usage limit", "usage_limit", "quota"]) => "Limit reached",
        _ if status == Some(529) || has(&["overload", "at capacity", "high demand"]) => "Overloaded",
        _ if status == Some(429) || has(&["rate limit", "rate_limit", "too many requests"]) => "Too many requests",
        Some(500..) => "Server error",
        _ if has(&["server_error", "server error"]) => "Server error",
        None if has(&["connect", "network", "socket", "fetch failed", "sending request"]) => "Connection lost",
        _ => "",
    }
}

/// The number of a server where it only stands in words: "503 service unavailable", "API error (status 429 ..".
fn answered(said: &str) -> Option<u64> {
    let before = ["", "status", "error", "code", "http"];
    let mut last = "";
    said.split(|it: char| !it.is_alphanumeric()).filter(|it| !it.is_empty()).find_map(|word| {
        let is = before.contains(&std::mem::replace(&mut last, word));
        word.parse().ok().filter(|it| is && (400..600).contains(it))
    })
}

/// A browser that is not Nova's, and what an agent wants there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Away {
    /// The address, or the page in a file. Empty: it does not say one.
    pub at: String,
    /// The browser by the one name that Nova has for it, whatever its tool is called. Empty for a command.
    pub who: String,
    /// The program that a command names for it.
    pub app: String,
    /// The step that wants it, as its program calls it.
    pub call: String,
}

impl Away {
    pub fn to(at: impl Into<String>) -> Self {
        Self { at: at.into(), ..Self::default() }
    }

    pub(crate) fn of(self, call: &Value) -> Self {
        Self { call: call.as_str().unwrap_or_default().into(), ..self }
    }
}

/// The page that this command shows in another program than Nova.
pub fn opens_outside(command: &str) -> Option<Away> {
    const OPEN: [&str; 6] = ["open", "xdg-open", "start", "start-process", "explorer", "sensible-browser"];
    // Behind these another command begins.
    const BEFORE: [&str; 10] = ["&&", "||", "|", "&", "cmd", "c", "powershell", "pwsh", "-c", "-command"];
    let page = |low: &str| {
        ["http://", "https://"].iter().any(|start| low.starts_with(start))
            || [".html", ".htm"].iter().any(|end| low.ends_with(end))
    };
    // These say with `-a` which program, and what else stands there is no name.
    const BY_FLAG: [&str; 3] = ["open", "xdg-open", "sensible-browser"];
    let bare = |word: &str| word.trim_matches(['"', '\'', ';', '(', ')']).to_owned();
    command.lines().find_map(|line| {
        let (mut rest, mut begins, mut opens, mut app) = (line.trim_start(), true, false, String::new());
        let (mut by_flag, mut flag) = (false, String::new());
        while !rest.is_empty() {
            let (word, whole, next) = if opens { argument(rest) } else { (None, first(rest), after(rest)) };
            let bare = word.unwrap_or_else(|| bare(whole));
            let low = bare.to_lowercase();
            if opens && page(&low) {
                return Some(Away { app, ..Away::to(bare) });
            }
            let name = low.rsplit(['/', '\\']).next().unwrap_or_default().trim_end_matches(".exe");
            let over = whole.ends_with(';') || BEFORE.contains(&name);
            let starts = begins && OPEN.contains(&name);
            if over || starts {
                (app, by_flag) = (String::new(), BY_FLAG.contains(&name));
            } else if opens && app.is_empty() && !bare.is_empty() && !bare.starts_with('-') {
                app = if !by_flag || ["-a", "-b"].contains(&&*flag) { bare.clone() } else { app };
            }
            (begins, opens) = (over, !over && (opens || starts));
            flag = low;
            rest = next.trim_start();
        }
        None
    })
}

/// Why a program did not open an old talk, when that is only because the talk is not there, not for this folder, or because it
/// opens none at all. For any other reason nobody knows whose it was.
pub fn talk_is_gone(why: &str) -> bool {
    why.contains(" no longer has this session")
        || why.contains(" can't resume this session in this folder")
        || why.contains(" can't resume old sessions.")
}

/// In `Start::resume` before the name of a session that Nova did not begin. Its program goes on in a copy, and until that has
/// a name of its own the original stays marked so. An older Nova does not find such a session and leaves it alone.
const COPY: &str = "fork:";

/// To go on with a copy of this one.
pub fn copy_of(original: &str) -> String {
    format!("{COPY}{original}")
}

/// Stands between that name and the place up to which the copy is to go. No program has a space in either.
const AT: &str = " at ";

/// The same, but of what was said up to this place alone: `Event::Place` told it. The original can have gone on since.
pub fn copy_at(original: &str, place: &str) -> String {
    format!("{COPY}{original}{AT}{place}")
}

/// Which session is to be copied before anything is said in it.
pub fn original(resume: &str) -> Option<&str> {
    resume.strip_prefix(COPY).map(|it| it.split_once(AT).map_or(it, |it| it.0))
}

/// Up to which place. Nothing: all of it.
pub fn place(resume: &str) -> Option<&str> {
    resume.strip_prefix(COPY)?.split_once(AT).map(|it| it.1)
}

/// Whether what its program calls the talk now is a copy. The name of the original is none, and neither is no name: what is
/// said next would go into the session of somebody else.
pub fn is_copy(original: &str, now: &str) -> bool {
    !now.is_empty() && now != original
}

/// Said when it is none.
pub fn no_copy(label: &str) -> String {
    format!("{label}{NO_COPY} Nova stopped it to keep the original safe.")
}

/// Whether a program says with this that it cannot open the copy of a session. Nothing else says so: who is not signed in,
/// offline or at a limit can open it later.
pub fn opens_no_copy(why: &str) -> bool {
    talk_is_gone(why) || made_no_copy(why) || why.contains(NOT_COPIED) || nova_model::other_account(why)
}

const NOT_COPIED: &str = " can't copy this session: ";

pub(crate) fn not_copied(label: &str, said: &str) -> String {
    if nova_model::other_account(said) { said.into() } else { format!("{label}{NOT_COPIED}{said}") }
}

/// What a program complained of when it ended, where that says that there is no copy of this session or of this place in it.
pub(crate) fn why_no_copy(label: &str, complaints: &str, original: &str) -> Option<String> {
    let says = |line: &str| {
        let line = line.trim();
        let line = line.strip_prefix("Error: ").or_else(|| line.strip_prefix("error: ")).unwrap_or(line);
        let starts = ["unknown option", "No conversation found", "No message found"];
        starts.iter().any(|it| line.starts_with(it)) || no_such_talk(line, original)
    };
    complaints.lines().map(plain).find(|it| says(it)).map(|it| not_copied(label, &one_line(&it, 200)))
}

const NO_COPY: &str = " made no copy of this session.";

/// Whether that is why it ended.
pub fn made_no_copy(why: &str) -> bool {
    why.contains(NO_COPY)
}

/// Whether these words of a program say that there is no such talk, and nothing else. What it does not find can also be who
/// is signed in.
pub(crate) fn no_such_talk(said: &str, talk: &str) -> bool {
    // Its name says nothing, wherever it stands. What is missing has to be the session itself, and not something of it.
    let (low, talk) = (said.to_lowercase(), talk.to_lowercase());
    let names = !talk.is_empty() && low.contains(&talk);
    let low = if names { low.replace(&talk, " ") } else { low };
    let words =
        low.split(|c: char| !c.is_alphanumeric()).filter(|it| !it.is_empty() && !["id", "with", "the"].contains(it));
    let low = words.collect::<Vec<_>>().join(" ");
    let whole = [
        "session not found",
        "session was not found",
        "session does not exist",
        "no such session",
        "not found session",
    ];
    let low = ["internal ", "error "].iter().fold(&*low, |low, it| low.strip_prefix(it).unwrap_or(low));
    whole.contains(&low) || names && ["resource not found", "not found"].contains(&low)
}

/// Why a program did not start. That another account is signed in stays as it is said, so that the host knows it.
pub(crate) fn no_start(label: &str, said: &str) -> String {
    if nova_model::other_account(said) { said.into() } else { format!("{label} didn't start: {said}") }
}

fn first(rest: &str) -> &str {
    rest.split_whitespace().next().unwrap_or_default()
}

fn after(rest: &str) -> &str {
    &rest[first(rest).len()..]
}

/// The next word as a shell takes it: what stands in quotes is one, and so is what has a space behind `\`. Then as it was
/// written, and the rest. `None`: it is a plain word, or a quote that begins further out ends here.
fn argument(rest: &str) -> (Option<String>, &str, &str) {
    if let Some(quote) = rest.chars().next().filter(|it| ['"', '\''].contains(it))
        && let Some(end) = rest[1..].find(quote)
    {
        let whole = end + 2 + first_len(&rest[end + 2..]);
        return (Some(rest[1..=end].into()), &rest[..whole], &rest[whole..]);
    }
    let (mut end, mut word) = (first(rest).len(), first(rest).to_owned());
    while word.ends_with('\\') && rest[end..].starts_with(' ') && !first(&rest[end + 1..]).is_empty() {
        let more = first_len(&rest[end + 1..]);
        word.pop();
        word = format!("{word} {}", &rest[end + 1..end + 1 + more]);
        end += 1 + more;
    }
    let is_one = word.contains(' ');
    (is_one.then(|| word.trim_matches(['"', '\'', ';']).into()), &rest[..end], &rest[end..])
}

/// How much belongs to a word that goes on here.
fn first_len(rest: &str) -> usize {
    rest.find(char::is_whitespace).unwrap_or(rest.len())
}

/// What stands in a list. Nothing when it is none.
pub(crate) fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// Words that come as they are or in blocks.
pub(crate) fn whole(content: &Value) -> String {
    match content {
        Value::String(words) => words.clone(),
        blocks => list(blocks).iter().filter_map(|block| block["text"].as_str()).collect(),
    }
}

/// A step of a plan, and where it stands in the words that all programs have for it.
pub(crate) fn step(text: &Value, state: &Value) -> Step {
    Step { text: text.as_str().unwrap_or_default().into(), state: stands(state), at: None }
}

pub(crate) fn stands(state: &Value) -> StepState {
    match state.as_str() {
        Some("completed") => StepState::Done,
        Some("in_progress" | "inProgress") => StepState::Now,
        _ => StepState::Todo,
    }
}

/// The folder of a thread, written the ways a program may write it.
#[derive(Default)]
pub(crate) struct Folder(Vec<String>);

impl Folder {
    pub fn new(path: &Path) -> Self {
        let mut ways = vec![slashes(&path.to_string_lossy())];
        ways.extend(files::real(path).map(|path| slashes(&path.to_string_lossy())));
        ways.dedup();
        Self(ways)
    }

    /// As a log names it. It can be gone, or at another computer, so nobody looks for it.
    pub fn recorded(path: &str) -> Self {
        Self(vec![slashes(path)])
    }

    /// The path below the folder, or the whole path when it is somewhere else.
    pub fn below(&self, path: &str) -> String {
        let path = slashes(path);
        let same = |a: &str, b: &str| if cfg!(windows) { a.eq_ignore_ascii_case(b) } else { a == b };
        let below = self.0.iter().find_map(|folder| {
            let (start, rest) = path.split_at_checked(folder.len())?;
            (same(start, folder) && (rest.is_empty() || rest.starts_with('/'))).then(|| rest.trim_start_matches('/'))
        });
        match below {
            Some("") => ".".into(),
            Some(below) => below.into(),
            None => path,
        }
    }
}

fn slashes(path: &str) -> String {
    let path = files::bare(Path::new(path)).to_string_lossy().into_owned();
    let path = if cfg!(windows) { path.replace('\\', "/") } else { path };
    path.trim_end_matches('/').into()
}

/// The first line that says something, cut at `most` characters.
/// A kind of helper as its program names it. That of the ordinary one says nothing.
pub(crate) fn kind(name: &str) -> String {
    let plain = ["general-purpose", "general", "default", "worker", "task", "agent", "claude"];
    if plain.contains(&name) { String::new() } else { one_line(name, 40) }
}

pub(crate) fn one_line(text: &str, most: usize) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
    match line.char_indices().nth(most) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line.into(),
    }
}

/// A program's own words, without terminal colours and the signs Nova does not use.
pub(crate) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for char in bare(text).chars() {
        match char {
            '\u{b7}' | '\u{2014}' => {
                out.truncate(out.trim_end().len());
                out.push(',');
            }
            _ => out.push(char),
        }
    }
    out.trim().into()
}

/// Without terminal colours, and otherwise as it was printed. Of a line written over itself only the last state.
fn bare(text: &str) -> Cow<'_, str> {
    let (mut out, mut from) = (String::new(), 0);
    while let Some(at) = memchr2(b'\x1b', b'\r', &text.as_bytes()[from..]) {
        let (plain, rest) = text[from..].split_at(at);
        out.push_str(plain);
        let mut rest = rest.chars();
        if rest.next() == Some('\r') {
            if !matches!(rest.clone().next(), None | Some('\n')) {
                out.truncate(out.rfind('\n').map_or(0, |at| at + 1));
            }
        } else if rest.next() == Some('[') {
            rest.find(|end| ('@'..='~').contains(end));
        }
        from = text.len() - rest.as_str().len();
    }
    // Most of what commands print has neither of them, and is not copied.
    if from == 0 { text.into() } else { (out + &text[from..]).into() }
}

/// So much of what a call gave is kept with it.
const OUT: usize = 4 << 10;

/// What a command said, at most its end: that is where it says what went wrong.
pub(crate) fn said(text: &str) -> String {
    let text = bare(text);
    let text = text.trim_end().trim_start_matches('\n');
    if text.len() <= OUT {
        return text.into();
    }
    let end = &text[text.ceil_char_boundary(text.len() - OUT)..];
    format!("…\n{}", end.split_once('\n').map_or(end, |(_, whole)| whole))
}

/// The last lines of what a command said in the colours that its program gave them, for `Call::inked`. Nothing where it gave none.
pub(crate) fn inked(text: &str) -> Vec<String> {
    /// So many letters of a line.
    const WIDE: usize = 300;
    let mut lines = VecDeque::new();
    if !text.contains("\u{1b}[") {
        return vec![];
    }
    let mut keep = |line: &str| {
        let line = line.trim_end();
        if nova_model::inks(line).iter().any(|it| !it.1.trim().is_empty()) {
            lines.push_back(line.to_owned());
            if lines.len() > INKED {
                lines.pop_front();
            }
        }
    };
    // `wrote`: the colour of the last letter of the line.
    let (mut line, mut letters, mut wrote, mut ink) = (String::new(), 0, 0, 0);
    let mut chars = text.chars().peekable();
    while let Some(char) = chars.next() {
        match char {
            '\n' => {
                keep(&line);
                (line, letters, wrote) = (String::new(), 0, 0);
            }
            '\u{1b}' if chars.next() == Some('[') => {
                let mut says = String::new();
                let end = chars.find(|it| {
                    let ends = ('@'..='~').contains(it);
                    if !ends {
                        says.push(*it);
                    }
                    ends
                });
                if end == Some('m') {
                    ink = takes(&says, ink);
                }
            }
            '\u{1b}' => {}
            '\r' if chars.peek().is_none_or(|next| *next == '\n') => {}
            '\r' => (line, letters, wrote) = (String::new(), 0, 0),
            _ if letters < WIDE => {
                if wrote != ink {
                    line.push_str(&format!("\u{1b}{ink}"));
                    wrote = ink;
                }
                line.push(char);
                letters += 1;
            }
            _ => {}
        }
    }
    keep(&line);
    let any = lines.iter().any(|line| nova_model::inks(line).iter().any(|it| it.0 != 0));
    if any { lines.into() } else { vec![] }
}

/// The colour after these numbers. What lies behind the letters and how thick they are is left out: there is one ground.
fn takes(numbers: &str, mut ink: Ink) -> Ink {
    /// More quietly than the others.
    const QUIET: Ink = 8;
    // Which of the three are strong in it.
    let of = |rgb: [u16; 3]| {
        let (most, least) = (rgb.into_iter().max().unwrap_or(0), rgb.into_iter().min().unwrap_or(0));
        if most - least < 40 {
            return if most < 170 { QUIET } else { 0 };
        }
        rgb.iter().enumerate().filter(|it| *it.1 > (most + least) / 2).fold(0, |ink, it| ink | 1 << it.0)
    };
    let mut all = numbers.split([';', ':']).map(|it| it.parse::<u16>().unwrap_or(0));
    while let Some(n) = all.next() {
        ink = match n {
            0 | 39 | 30 | 37 | 97 => 0,
            31..=36 => (n - 30) as Ink,
            91..=96 => (n - 90) as Ink,
            2 | 90 => QUIET,
            22 if ink == QUIET => 0,
            38 | 48 | 58 => {
                let new = match (all.next(), all.next()) {
                    (Some(5), Some(it @ 0..=15)) if it % 8 == 7 || it == 0 => 0,
                    (Some(5), Some(8)) => QUIET,
                    (Some(5), Some(it @ 1..=15)) => (it % 8) as Ink,
                    (Some(5), Some(it @ 16..=231)) => of([(it - 16) / 36, (it - 16) / 6 % 6, (it - 16) % 6]
                        .map(|it| if it == 0 { 0 } else { 55 + it * 40 })),
                    (Some(5), Some(it)) => of([it.saturating_sub(232) * 10 + 8; 3]),
                    (Some(2), Some(red)) => {
                        of([red.min(255), all.next().unwrap_or(0).min(255), all.next().unwrap_or(0).min(255)])
                    }
                    _ => ink,
                };
                if n == 38 { new } else { ink }
            }
            _ => ink,
        };
    }
    ink
}

/// The end of what a command behind the turn wrote into its file.
pub(crate) fn end_of(file: &str) -> String {
    let read = || {
        let mut file = fs::File::open(file)?;
        let most = OUT as u64 * 4;
        file.seek(SeekFrom::Start(file.metadata()?.len().saturating_sub(most)))?;
        let mut end = vec![];
        file.take(most).read_to_end(&mut end)?;
        std::io::Result::Ok(String::from_utf8_lossy(&end).into_owned())
    };
    read().unwrap_or_default()
}

/// What was found or answered, at most its beginning.
pub(crate) fn found(text: &str) -> String {
    let text = bare(text);
    let text = text.trim();
    if text.len() <= OUT {
        return text.into();
    }
    let start = &text[..text.floor_char_boundary(OUT)];
    format!("{}\n…", start.rsplit_once('\n').map_or(start, |(whole, _)| whole))
}

/// Which lines of a file were read.
pub(crate) fn part(first: Option<u64>, count: Option<u64>, all: Option<u64>) -> String {
    match (first, count, all) {
        (_, Some(count), Some(all)) if count >= all => String::new(),
        (Some(first), Some(count), _) if count > 1 => format!("Lines {first} to {}", first + count - 1),
        (Some(first), Some(1), _) => format!("Line {first}"),
        _ => String::new(),
    }
}

/// The changed lines of a unified diff, each with its sign. `@@ ` begins what is said about them: where they stand.
pub(crate) fn hunks(diff: &str) -> String {
    let mut out: Vec<String> = vec![];
    for line in diff.lines() {
        if let Some(place) = line.strip_prefix("@@") {
            let new = place.split('+').nth(1).unwrap_or("");
            let digits: String = new.chars().take_while(char::is_ascii_digit).collect();
            out.push(if digits.is_empty() { "@@".into() } else { format!("@@ Line {digits}") });
        } else if !["+++ ", "--- ", "diff ", "index ", "\\ No newline"].iter().any(|start| line.starts_with(start)) {
            out.push(line.into());
        }
    }
    found_lines(out)
}

fn found_lines(lines: Vec<String>) -> String {
    let (mut size, mut out) = (0, vec![]);
    for line in &lines {
        size += line.len() + 1;
        if size > OUT {
            out.push("@@ And more".into());
            break;
        }
        out.push(bare(line));
    }
    out.join("\n")
}

/// The lines that one text took and gave to become the other, with two around them.
pub(crate) fn became(old: &str, new: &str) -> String {
    const AROUND: usize = 2;
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let (start, end) = unchanged(&old, &new);
    let with = |sign: char, lines: &[&str]| lines.iter().map(|line| format!("{sign}{line}")).collect::<Vec<_>>();
    let from = start.saturating_sub(AROUND);
    let mut out = if old.is_empty() { vec![] } else { vec![format!("@@ Line {}", from + 1)] };
    out.extend(with(' ', &old[from..start]));
    out.extend(with('-', &old[start..old.len() - end]));
    out.extend(with('+', &new[start..new.len() - end]));
    out.extend(with(' ', &old[old.len() - end..old.len() - end + end.min(AROUND)]));
    found_lines(out)
}

pub(crate) fn lines(text: &str) -> String {
    match text.lines().count() {
        0 => "no output".into(),
        some => count(some as u64, "line", "lines"),
    }
}

pub(crate) fn count(count: u64, one: &str, more: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { more })
}

/// A search may give both counts. The number of matches tells more.
pub(crate) fn search(matches: &Value, files: &Value) -> Option<String> {
    matches.as_u64().map(|n| count(n, "match", "matches")).or_else(|| files.as_u64().map(|n| count(n, "file", "files")))
}

/// What came of a command. A number of tests in what it printed is none of its own where it only reads: `tail` of an old log.
pub fn ran(command: &str, output: &str, exit: Option<i64>) -> String {
    match (tests(output).filter(|_| !nova_model::only_reads(command)), exit) {
        (Some(Tests { failed: 0, passed: 0, none: true, .. }), _) => nova_model::NO_TESTS.into(),
        (Some(Tests { failed: 0, passed, .. }), _) => format!("{passed} passed"),
        (Some(Tests { failed, passed: 0, .. }), _) => format!("{failed} failed"),
        (Some(Tests { failed, passed, .. }), _) => format!("{failed} failed, {passed} passed"),
        (None, Some(exit)) if exit != 0 => format!("exit {exit}"),
        _ => lines(output),
    }
}

/// Whether what a command printed counts all of its tests, says that none failed, and holds nothing that speaks against it. That is
/// all that one can go by when a `| tail` stands between the tests and how they ended.
fn counts_all(it: &Tests) -> bool {
    it.whole && it.failed == 0 && it.passed > 0
}

/// What says that a command that is over went well. `known`: its agent says how it ended.
pub fn proven(output: &str, known: bool) -> Proven {
    match (tests(output), known) {
        (Some(it), _) if counts_all(&it) => Proven::Count,
        (Some(it), true) if it.strange => Proven::Strange,
        (Some(it), true) if !it.clean => Proven::Unsure,
        (_, true) => Proven::Exit,
        _ => Proven::Nothing,
    }
}

/// What says anywhere in a line that something failed.
const SAYS: [&str; 11] = [
    " target failed",
    " targets failed",
    " did not run",
    "not met",
    ": *** ",
    "not reached",
    "does not meet",
    "panicked at",
    "core dumped",
    "BUILD FAIL",
    "Segmentation fault",
];

/// Whether this line says that something failed: "FAIL src/till.test.ts", "Error: no tax", "npm error code 1", "exit 1", and that
/// a run fell short of something. No later count makes that good again. The name of a test stands behind a sign.
/// `says`: those of `SAYS` that there are in all that was printed. A run prints a line for each test, so none of them is copied.
fn speaks_against(line: &str, says: &[&str]) -> bool {
    const BEGINS: [&str; 10] =
        ["FAIL", "FAILED", "ERROR", "ERR!", "FATAL", "Failed!", "Killed", "Aborted", "ELIFECYCLE", "Traceback"];
    let line = line.trim_start_matches(['=', '!', '-', ' ', '\t']);
    let mut words = line.split_whitespace();
    let Some(first) = words.next() else { return false };
    let next = words.next().unwrap_or_default();
    // "Failures: 0"
    let none = next.trim_end_matches([',', '.']) == "0";
    let names = || {
        let low = first.to_lowercase();
        ["error:", "err:", "fail", "fatal:", "interrupted:"].iter().any(|it| low.contains(it))
    };
    let begins = BEGINS.contains(&first)
        || first.ends_with(':') && names()
        || first.get(..6).is_some_and(|it| it.eq_ignore_ascii_case("error["))
        || first.starts_with("ERR_")
        || first.eq_ignore_ascii_case("error") && (next == "Command" || next.starts_with("TS"))
        || first == "npm" && ["ERR!", "error"].contains(&next)
        || next == "interrupted";
    begins && !none || says.iter().any(|it| line.contains(it)) || ends_badly(line)
}

/// "exit 1", "EXIT: 2", "rc=1", "exited with code 101", "Command exited with non-zero status 1".
fn ends_badly(line: &str) -> bool {
    // Of other letters one can become two, and the second of them parts a word.
    let line = if line.is_ascii() { line.into() } else { Cow::from(line.to_lowercase()) };
    let is = |it: &str, all: &[&str]| all.iter().any(|one| it.eq_ignore_ascii_case(one));
    let number = |it: &str| it.parse::<u32>().is_ok_and(|it| it != 0);
    let mut words = line.split(|c: char| !c.is_alphanumeric()).filter(|it| !it.is_empty());
    let mut few = words.clone();
    if let (Some(name), Some(code), None) = (few.next(), few.next(), few.next())
        && is(name, &["rc", "ec", "code", "status"])
    {
        return number(code);
    }
    // Most lines have no x.
    if memchr2(b'x', b'X', line.as_bytes()).is_none() {
        return false;
    }
    while let Some(word) = words.next() {
        let mut more = words.clone().take(6);
        if is(word, &["exit", "exited", "exitcode"])
            && more.find(|it| !is(it, &["with", "code", "non", "zero", "status", "is", "was"])).is_some_and(number)
        {
            return true;
        }
    }
    false
}

#[derive(Default)]
struct Tests {
    passed: u64,
    /// With those that broke before they could fail, and those that took too long.
    failed: u64,
    whole: bool,
    /// Its program says that there were none.
    none: bool,
    /// Nothing in all of it speaks against that.
    clean: bool,
    /// No program that is known here counted them.
    strange: bool,
}

/// The numbers in a line that sums up: "3 passed, 1 error in 0.50s", "Tests:  2 failed, 46 passed, 48 total". And whether that is
/// such a line at all, for the name of a test can have such words too.
fn sums_up(line: &str) -> Option<(Option<u64>, Option<u64>)> {
    const HEADS: [&str; 8] =
        ["test result:", "Tests:", "Test Suites:", "Test Files ", "Tests ", "Summary [", "Errors ", "Cancelled "];
    let line = line.trim_start();
    let ruled = line.starts_with("==");
    let line = line.trim_start_matches(['=', ' ']);
    let head = HEADS.iter().any(|it| line.starts_with(it));
    let words: Vec<&str> = line.split(|c: char| !c.is_alphanumeric()).filter(|it| !it.is_empty()).collect();
    let number = |at: usize| words.get(at)?.parse::<u64>().ok();
    // "in 0.12s", and not "in 3 files".
    let took = words.last().and_then(|it| it.strip_suffix('s'));
    let timed = took.is_some_and(|it| !it.is_empty() && it.bytes().all(|b| b.is_ascii_digit()));
    let after = |at: usize| words.get(at + 1).copied().unwrap_or_default();
    // It stands alone, or with other numbers and how long it took. "2 failed payments are shown" is a name.
    let bare = |at: usize| {
        words.get(at + 2).is_none_or(|it| it.starts_with(|c: char| c.is_ascii_digit()) || ["in", "out"].contains(it))
    };
    if !head && !(number(0).is_some() && bare(0) && !line.contains('%')) {
        return None;
    }
    let (mut passed, mut failed) = (None, None);
    for at in 0..words.len() {
        let Some(n) = number(at) else { continue };
        match (after(at), words.get(at + 2).copied().unwrap_or_default()) {
            ("passed" | "passing", _) => passed = passed.or(Some(n)),
            ("failed" | "failing", _) | ("timed", "out") => failed = Some(failed.unwrap_or(0) + n),
            // Alone it can be what a compiler counts.
            ("error" | "errors", next)
                if ruled || head || passed.is_some() || failed.is_some() || next == "in" && timed =>
            {
                failed = Some(failed.unwrap_or(0) + n);
            }
            _ => {}
        }
    }
    (passed.is_some() || failed.is_some()).then_some((passed, failed))
}

/// Where a number stands before one of the words that count tests. A line without such a place is no count.
fn counts(output: &str) -> Vec<usize> {
    let mut all: Vec<_> = ["passed", "passing", "failed", "failing", "timed", "error"]
        .iter()
        .flat_map(|word| memmem::find_iter(output.as_bytes(), word.as_bytes()))
        .filter(|at| {
            let before = output[..*at].trim_end_matches(|c: char| !c.is_alphanumeric());
            before.len() < *at && before.ends_with(|c: char| c.is_ascii_digit())
        })
        .collect();
    all.sort_unstable();
    all
}

/// What a test run says of itself. Its last count counts, and Cargo has one for each program, so those add up. A failure that was
/// counted once stays: of two that run one after the other, the second one does not know of the first.
fn tests(output: &str) -> Option<Tests> {
    let output = &*bare(output);
    let counts = counts(output);
    let has = |it: &&str| memmem::find(output.as_bytes(), it.as_bytes()).is_some();
    // So it is with most of what commands print, and then no line of it is looked at.
    if counts.is_empty() && !["no test", "No test", "collected 0 items"].iter().any(has) {
        return None;
    }
    let says: Vec<&str> = SAYS.into_iter().filter(has).collect();
    let lines = || output.lines().map(str::trim_end);
    // "ok  	shop/pay	0.01s [no tests to run]", "?   	shop/pay	[no test files]"
    let go = |it: &str| it.starts_with("ok  \t") || it.starts_with("?   \t");
    let empty = |it: &str| {
        let it = it.trim_start_matches(['=', ' ', '\t']);
        go(it) && (it.ends_with("[no test files]") || it.ends_with("[no tests to run]"))
            || [
                "No tests found",
                "Error: No tests found",
                "No test files found",
                "no tests ran",
                "collected 0 items",
                "error: no tests to run",
            ]
            .iter()
            .any(|says| it.starts_with(says))
    };
    let mut all = Tests { none: lines().any(empty) && !lines().any(|it| go(it) && !empty(it)), ..Tests::default() };
    // Which test files there were stands in a line of its own, over that of the tests.
    let (mut counted, mut files, mut loose) = (false, false, None);
    // The last word can be how it ended, alone: `echo $?`.
    let last = lines().rfind(|it| !it.trim().is_empty()).and_then(|it| it.trim().parse::<u32>().ok());
    let mut against = last.is_some_and(|it| it != 0);
    let mut end = 0;
    for line in output.split_inclusive('\n') {
        let from = end;
        end += line.len();
        let counts = counts.partition_point(|at| *at < from) < counts.partition_point(|at| *at < end);
        let line = line.trim_end();
        let start = line.trim_start();
        let Some((passed, failed)) = counts.then(|| sums_up(line)).flatten() else {
            // "Error: No tests found" says how many there were, and how it ended says whether that is bad.
            let bad = speaks_against(line, &says) && !empty(line);
            // Cargo begins with the next program, and its count is still to come.
            if bad || start.starts_with("running ") && (start.ends_with(" test") || start.ends_with(" tests")) {
                all.whole = false;
                all.none = false;
            }
            against |= bad;
            if counts {
                loose = in_passing(line).or(loose);
            }
            continue;
        };
        (counted, all.none) = (true, all.none && passed.unwrap_or(0) == 0);
        let (cargo, was) = (start.starts_with("test result:"), all.failed);
        if let Some(passed) = passed {
            all.passed = if cargo { all.passed + passed } else { passed };
        }
        all.failed = match failed {
            Some(more) if cargo => was + more,
            Some(more) if more > 0 => more,
            _ => was,
        };
        files |= start.starts_with("Test Suites:") || start.starts_with("Test Files ");
        if passed.is_some() {
            let timed = start.rsplit_once(" in ").is_some_and(|it| it.1.starts_with(|c: char| c.is_ascii_digit()));
            all.whole = cargo
                || timed
                || start.starts_with("Summary [")
                || files && (start.starts_with("Tests:") && start.contains(" total") || start.starts_with("Tests "));
        }
    }
    all.whole &= !against;
    all.clean = !against;
    match loose {
        Some((passed, failed)) if !counted => {
            Some(Tests { passed, failed, clean: !against, strange: !against, ..Tests::default() })
        }
        _ => (counted || all.none).then_some(all),
    }
}

/// Such a count in a line that says something else too: "Done: 40 passed, 2 failed".
fn in_passing(line: &str) -> Option<(u64, u64)> {
    let parts: Vec<&str> = line.split(|char: char| !char.is_alphanumeric()).filter(|part| !part.is_empty()).collect();
    let count = |what| parts.windows(2).find(|two| two[1] == what).and_then(|two| two[0].parse::<u64>().ok());
    match (count("passed"), count("failed")) {
        (None, None) => None,
        (passed, failed) => Some((passed.unwrap_or(0), failed.unwrap_or(0))),
    }
}

pub(crate) fn sum(a: Changes, b: Changes) -> Changes {
    Changes { files: a.files + b.files, added: a.added + b.added, removed: a.removed + b.removed }
}

/// Counts the lines of a unified diff.
pub(crate) fn patch(diff: &str) -> Changes {
    let mut changes = Changes { files: 1, ..Changes::default() };
    for line in diff.lines().filter(|line| !line.starts_with("+++ ") && !line.starts_with("--- ")) {
        changes.added += u32::from(line.starts_with('+'));
        changes.removed += u32::from(line.starts_with('-'));
    }
    changes
}

fn unchanged(old: &[&str], new: &[&str]) -> (usize, usize) {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..].iter().rev().zip(new[start..].iter().rev()).take_while(|(a, b)| a == b).count();
    (start, end)
}

/// Counts the lines that differ. A change too large to compare counts everything between its first and last line.
pub(crate) fn differ(old: &str, new: &str) -> Changes {
    let (old, new): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
    let (start, end) = unchanged(&old, &new);
    let (old, new) = (&old[start..old.len() - end], &new[start..new.len() - end]);
    let mut kept = 0;
    if old.len() * new.len() <= 4_000_000 {
        let mut row = vec![0; new.len() + 1];
        for a in old {
            let mut corner = 0;
            for (at, b) in new.iter().enumerate() {
                let above = row[at + 1];
                row[at + 1] = if a == b { corner + 1 } else { above.max(row[at]) };
                corner = above;
            }
        }
        kept = row[new.len()];
    }
    Changes { files: 1, added: (new.len() - kept) as u32, removed: (old.len() - kept) as u32 }
}

const CHROME: &str = nova_model::OUTSIDE[0];
const EDGE: &str = nova_model::OUTSIDE[1];
const PLAYWRIGHT: &str = nova_model::OUTSIDE[2];
pub(crate) const OF_CODEX: &str = nova_model::OUTSIDE[3];
const A_MAC: &str = nova_model::OUTSIDE[4];
const A_COMPUTER: &str = nova_model::OUTSIDE[5];
/// That of OMP.
pub(crate) const ITS_OWN: &str = "its own browser";
/// A command opens a page there.
pub const THEIRS: &str = "your browser";
/// What a program of an agent runs by itself, and not in a shell.
const SCRIPT: &str = "JavaScript";

/// How the person says it: what an agent has in hand then is not a tool, but their own computer.
pub(crate) fn computer() -> &'static str {
    if cfg!(target_os = "macos") { A_MAC } else { A_COMPUTER }
}

/// Whether such a step has one word for something that is not of Nova. All others with one word are tools of the agent's own.
pub fn is_outside(name: &str) -> bool {
    [CHROME, EDGE, SCRIPT].contains(&name)
}

/// The address in a piece of code, if there is just one: of several nobody knows which it opens.
pub(crate) fn only_address(code: &str) -> Option<&str> {
    let ends = |c: char| c.is_whitespace() || "'\"`<>(){}\\".contains(c);
    let mut all = code.split(ends).filter(|it| it.starts_with("https://") || it.starts_with("http://"));
    let first = all.next()?;
    all.all(|it| it == first).then_some(first)
}

/// The address that this step opens in a browser which is not Nova's. Empty: it is one, and does not say where.
pub(crate) fn site(tool: &Tool, input: &Value) -> Option<Away> {
    match tool {
        Tool::Run => opens_outside(input["command"].as_str()?),
        Tool::Other(name) if [CHROME, EDGE, PLAYWRIGHT, OF_CODEX, ITS_OWN].contains(&&**name) => {
            Some(Away { who: name.clone(), ..Away::to(input["url"].as_str().unwrap_or_default()) })
        }
        _ => None,
    }
}

/// The last picture of what a tool gave, in base64. A larger one than a screen gives is not kept.
pub(crate) fn saw<'a>(blocks: impl DoubleEndedIterator<Item = &'a Value>) -> String {
    let last = blocks.rev().find(|it| it["type"] == "image");
    let data = last.and_then(|it| it["data"].as_str().or(it["source"]["data"].as_str()));
    data.filter(|it| it.len() < 20 << 20).unwrap_or_default().into()
}

/// A tool of a server that works in a browser outside of Nova or with the programs of the computer: which, and on what.
pub(crate) fn outside(name: &str, input: &Value) -> Option<(Tool, String)> {
    let low = name.to_lowercase().replace('_', "-");
    let who = match () {
        () if low.contains("playwright") => PLAYWRIGHT,
        () if ["claude-in-chrome", "chrome-devtools"].iter().any(|it| low.contains(it)) => CHROME,
        () if low.contains("computer-use") => computer(),
        () => return None,
    };
    let on = ["url", "app", "bundle_id", "element", "title"].iter().find_map(|it| input[it].as_str());
    let tool = name.split_once(' ').or_else(|| name.split_once("__")).map_or(name, |it| it.1);
    let tool = || tool.rsplit("browser_").next().unwrap_or(tool).replace('_', " ");
    Some((Tool::Other(who.into()), one_line(&on.map_or_else(tool, Into::into), 200)))
}

/// What stands in quotes right behind this.
fn given<'a>(code: &'a str, before: &str) -> Option<&'a str> {
    let rest = code.split_once(before)?.1.trim_start();
    let quote = rest.chars().next().filter(|it| "\"'`".contains(*it))?;
    rest[1..].split_once(quote).map(|it| it.0)
}

/// The same of a script that Codex runs for both. `had`: what the last one had in hand, for this one may go on with it.
pub(crate) fn scripted(input: &Value, had: &mut Option<(String, String)>) -> (Tool, String) {
    let code = input["code"].as_str().unwrap_or_default();
    let title = one_line(input["title"].as_str().unwrap_or_default(), 120);
    if let Some(app) = given(code, "getApp(") {
        // A name, a path or com.apple.Notes.
        let app = app.rsplit(['/', '\\']).next().unwrap_or(app);
        let app = app.strip_suffix(".app").or(app.strip_suffix(".exe")).unwrap_or(app);
        let is_id = app.matches('.').count() > 1 && !app.contains(' ');
        let app = if is_id { app.rsplit('.').next().unwrap_or(app) } else { app };
        *had = Some((computer().into(), one_line(app, 60)));
    } else {
        let object = || code.split_once("getBrowser(").and_then(|it| given(it.1.split(')').next()?, "id:"));
        let browser = given(code, "createBrowserTab(").or_else(|| given(code, "getBrowser(")).or_else(object);
        if let Some(browser) = browser.or_else(|| given(code, "browser:")) {
            let name = match browser {
                "chrome" => CHROME,
                "edge" => EDGE,
                _ => OF_CODEX,
            };
            *had = Some((name.into(), String::new()));
        }
    }
    let Some((who, app)) = had.clone() else { return (Tool::Other(SCRIPT.into()), title) };
    let site = || {
        let at = code.find("https://").or_else(|| code.find("http://"))?;
        code[at..].split(|c: char| c.is_whitespace() || "\"'`".contains(c)).next()
    };
    let does = if title.is_empty() { one_line(site().unwrap_or_default(), 200) } else { title };
    let both = [app, does].into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>();
    (Tool::Other(who), both.join(", "))
}

/// The question a permission asks.
pub(crate) fn may(tool: &Tool) -> String {
    match tool {
        Tool::Read => "Allow reading this?".into(),
        Tool::Search => "Allow searching here?".into(),
        Tool::Write => "Allow this change?".into(),
        Tool::Run => "Allow this command?".into(),
        Tool::Web => "Allow opening this address?".into(),
        Tool::Agent => "Allow another agent?".into(),
        Tool::Other(name) if name.is_empty() => "Allow an unnamed tool?".into(),
        Tool::Other(name) => format!("Allow {name}?"),
    }
}

/// Whether this word behind `/` changes what it may do, whatever stands behind it. In Nova the person chooses that, and
/// nowhere else. No program looks at the case. `reads`: it was told only to read.
fn loose(name: &str, word: &str, reads: bool) -> bool {
    let all: &[&str] = match name {
        // `yolo` and `plugin` are other names of two of them. Hooks and plugins bring commands that nobody is asked about.
        "grok" => &["always-approve", "yolo", "auto", "hooks-trust", "hooks-add", "plugins", "plugin"],
        // `normal` and `bypass-permissions` are other names of two in its list. The last three are what it calls these modes
        // elsewhere.
        "devin" if reads => {
            &["code", "normal", "smart", "bypass", "bypass-permissions", "dangerous", "yolo", "autonomous"]
        }
        "devin" => &["smart", "bypass", "bypass-permissions", "dangerous", "yolo", "autonomous"],
        // None stands in its list. Its own window has these.
        "antigravity" => &["permissions", "mode"],
        // These widen where it works, bring commands that nobody is asked about, or switch a tool on. `cd`, `worktree` and
        // `plugin` are other names of three. The last two only its own window has so far.
        "omp" => &[
            "add-dir",
            "move",
            "cd",
            "wt",
            "worktree",
            "ssh",
            "mcp",
            "marketplace",
            "plugins",
            "plugin",
            "computer",
            "settings",
            "extensions",
        ],
        _ => &[],
    };
    all.contains(&&*word.to_lowercase())
}

/// The word at the beginning of this that would do so, as it was written.
pub(crate) fn loosens(name: &str, text: &str, reads: bool) -> Option<String> {
    let word = text.split_whitespace().next()?.strip_prefix('/')?;
    // OMP takes `/mcp:add` for `/mcp add`. Elsewhere a colon stands in the name of a command.
    let word = if name == "omp" { word.split(':').next()? } else { word };
    loose(name, word, reads).then(|| format!("/{word}"))
}

pub(crate) fn not_passed_on(word: &str, label: &str) -> String {
    format!("Nova doesn't pass on {word}. Set permissions for {label} in Nova.")
}

/// Whether the box offers this word. Who is signed in has its own place, and one that sends secrets away is for who knows it
/// by name.
pub(crate) fn offers(name: &str, word: &str) -> bool {
    !loose(name, word, false) && !["login", "logout", "upload-secrets"].contains(&word)
}

/// For an agent that has words it has not read, and whose program cannot give them back.
pub(crate) fn leave_out(text: &str, last: bool) -> String {
    let first = one_line(text, 80);
    let which = if last { "my last message" } else { "my message" };
    if first.is_empty() {
        format!("Leave out {which}. I took it back.")
    } else {
        format!("Leave out {which} (\"{first}\"). I took it back.")
    }
}

/// The person chose `Auto`, and its program says that it is not there for this model, plan or version.
pub(crate) fn no_auto(label: &str) -> String {
    format!("{label} has no Auto mode here, so it asks before commands.")
}

pub(crate) fn too_old_to_hold(label: &str) -> String {
    format!("This version of {label} doesn't support permission settings. Update it.")
}

/// The person chose this, and its program would do more.
pub(crate) fn not_held(label: &str, rights: Rights) -> String {
    let what = match rights {
        Rights::All => return format!("{label} didn't accept its permissions."),
        Rights::Asks => "ask before commands",
        Rights::Reads => "read-only",
        Rights::Auto => "ask when it finds something risky",
    };
    format!("{label} can't be set to {what}. Choose another agent, or set Agent permissions to Bypass in Settings.")
}

/// For the session of a helper that the person stopped, where its program does not say so.
pub(crate) fn helper_stopped(name: &str) -> String {
    let name = nova_model::inert(&one_line(name, 80).replace('"', "'"));
    format!("Nova: the person stopped the helper \"{name}\". Do not wait for it, go on without it.")
}

/// Pictures the agents can see, as kind and base64, and the text with the paths of all other files below it.
pub(crate) fn attach(text: String, files: &[PathBuf], pictures: bool) -> (String, Vec<(&'static str, String)>) {
    let (mut text, mut seen, mut first) = (text, vec![], true);
    for file in files {
        let kind = match file.extension().map(|end| end.to_ascii_lowercase()).as_ref().and_then(|end| end.to_str()) {
            Some("png") => Some("image/png"),
            Some("jpg" | "jpeg") => Some("image/jpeg"),
            Some("gif") => Some("image/gif"),
            Some("webp") => Some("image/webp"),
            _ => None,
        };
        // The vendors refuse larger ones.
        let small = || fs::metadata(file).is_ok_and(|about| about.len() < 5 << 20);
        match kind.filter(|_| pictures && small()).and_then(|kind| Some((kind, fs::read(file).ok()?))) {
            Some((kind, bytes)) => seen.push((kind, base64::prelude::BASE64_STANDARD.encode(bytes))),
            None => {
                _ = write!(text, "{}\n- {}", if first { "\n\nFiles:" } else { "" }, file.display());
                first = false;
            }
        }
    }
    (text, seen)
}

/// The same with the pictures as two of the protocols want them.
pub(crate) fn with_images(text: String, files: &[PathBuf], pictures: bool) -> (String, Vec<Value>) {
    let (text, seen) = attach(text, files, pictures);
    let image = |(kind, data)| json!({"type": "image", "mimeType": kind, "data": data});
    (text, seen.into_iter().map(image).collect())
}

/// Half of a character. Programs written in JavaScript can cut one in two, which is not valid JSON; the halves are
/// carried in characters nobody uses until `Halves` puts them together.
const HALF: u32 = 0xF0000;

/// A line of JSON, also when it holds half a character or bytes that are no text. `None` when it is no JSON.
pub(crate) fn parse(line: &[u8]) -> Option<Value> {
    if let Ok(value) = serde_json::from_slice(line) {
        return Some(value);
    }
    let line = String::from_utf8_lossy(line);
    let mut out = String::with_capacity(line.len());
    let mut rest = &*line;
    let unit = |text: &str| {
        let unit = text.strip_prefix("\\u").and_then(|hex| u32::from_str_radix(hex.get(..4)?, 16).ok())?;
        (0xD800..0xE000).contains(&unit).then_some(unit)
    };
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let whole = |low: &str| unit(low).is_some_and(|low| low >= 0xDC00);
        let size = match unit(rest) {
            Some(high) if high < 0xDC00 && rest.get(6..).is_some_and(whole) => 12,
            Some(half) => {
                out.extend(char::from_u32(HALF + half - 0xD800));
                rest = &rest[6..];
                continue;
            }
            None => 1 + rest[1..].chars().next().map_or(0, char::len_utf8),
        };
        out.push_str(&rest[..size]);
        rest = &rest[size..];
    }
    out.push_str(rest);
    serde_json::from_str(&out).ok()
}

/// Puts halves of characters together again, across pieces of one stretch of words.
#[derive(Default)]
pub(crate) struct Halves(Option<(String, u16)>);

impl Halves {
    /// The first half of a character is there, and not yet the second.
    pub fn waits(&self) -> bool {
        self.0.is_some()
    }

    /// Whether one may stand in it: all of them begin with this byte.
    pub fn may_be_in(more: &str) -> bool {
        more.as_bytes().contains(&0xF3)
    }

    pub fn join(&mut self, part: &str, more: &str) -> String {
        let half =
            |char: char| (HALF..HALF + 0x800).contains(&(char as u32)).then(|| (char as u32 - HALF + 0xD800) as u16);
        let first = self.0.take().filter(|(of, _)| of == part).map(|(_, high)| high);
        if first.is_none() && !more.chars().any(|char| half(char).is_some()) {
            return more.into();
        }
        let mut units: Vec<u16> = first.into_iter().collect();
        for char in more.chars() {
            match half(char) {
                Some(unit) => units.push(unit),
                None => units.extend_from_slice(char.encode_utf16(&mut [0; 2])),
            }
        }
        if let Some(high) = units.pop_if(|last| (0xD800..0xDC00).contains(last)) {
            self.0 = Some((part.into(), high));
        }
        String::from_utf16_lossy(&units)
    }
}

/// `2026-12-22T19:00:00.5+01:00` in milliseconds since 1970.
pub fn time(text: &str) -> Option<i64> {
    let (day, rest) = text.split_once('T')?;
    let numbers = |text: &str, by: char| -> Option<Vec<i64>> { text.split(by).map(|n| n.parse().ok()).collect() };
    let [year, month, day] = numbers(day, '-')?[..] else { return None };
    let sign = rest.rfind(['+', '-', 'Z', 'z'])?;
    let (clock, zone) = rest.split_at(sign);
    let [hour, minute, second] = numbers(clock.split('.').next()?, ':')?[..] else { return None };
    let away = match (zone.as_bytes()[0], &numbers(&zone[1..], ':')) {
        (b'Z' | b'z', _) if zone.len() == 1 => 0,
        (b'+', Some(it)) if it.len() == 2 => it[0] * 60 + it[1],
        (b'-', Some(it)) if it.len() == 2 => -(it[0] * 60 + it[1]),
        _ => return None,
    };
    // Days since 1970, with a year that begins in March so that the odd day is its last.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days =
        365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + (153 * month + 2) / 5 + day
            - 719_469;
    Some((((days * 24 + hour) * 60 + minute - away) * 60 + second) * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_says_where_it_goes_only_when_it_names_one_address() {
        for (code, is) in [
            ("await browser.open('https://a.test/x?y=1')", Some("https://a.test/x?y=1")),
            ("open(`http://localhost:3000`); open(\"http://localhost:3000\")", Some("http://localhost:3000")),
            ("open('https://a.test'); open('https://b.test')", None),
            ("open(where)", None),
        ] {
            assert_eq!(only_address(code), is, "{code}");
        }
    }

    /// As the programs themselves word it.
    #[test]
    fn why_a_request_got_no_answer_is_said_in_two_or_three_words() {
        for (status, said, why) in [
            (Some(529), "overloaded", "Overloaded"),
            (Some(429), "rate_limit", "Too many requests"),
            (Some(500), "server_error", "Server error"),
            (Some(401), "authentication_failed", ""),
            (None, "unknown connection", "Connection lost"),
            (None, "serverOverloaded Selected model is at capacity. Please try a different model.", "Overloaded"),
            (None, "We are experiencing high demand, which may cause temporary errors.", "Overloaded"),
            (None, "stream disconnected before completion: error sending request", "Connection lost"),
            (None, "unexpected status 503 Service Unavailable: no such host", "Server error"),
            (None, "429 usage_limit_reached", "Limit reached"),
            (None, "503 service unavailable", "Server error"),
            (None, "Gemini API error (503): The model is overloaded.", "Overloaded"),
            (None, "rate_limited API error (status 429 Too Many Requests): slow down", "Too many requests"),
            (None, "idle_timeout inference idle timeout after 500s with no chunks", ""),
            (None, "Provider stream stalled while waiting for the next event", ""),
            (None, "", ""),
        ] {
            assert_eq!(no_answer(status, said), why, "{status:?} {said}");
        }
    }

    /// An agent chose the name, and it goes into a prompt.
    #[test]
    fn the_name_of_a_stopped_helper_loads_nothing() {
        let name = "Try $deploy on '@/tmp/a.txt'";
        let masked = nova_model::inert(name);
        assert_ne!(masked, name);
        let expect = format!("Nova: the person stopped the helper \"{masked}\". Do not wait for it, go on without it.");
        assert_eq!(helper_stopped(name), expect);
    }

    #[test]
    fn a_step_outside_of_nova_says_where() {
        let said = |name: &str, input: Value| outside(name, &input).map(|(tool, on)| (tool, on));
        let of = |who: &str, on: &str| Some((Tool::Other(who.into()), on.to_owned()));
        let page = json!({"url": "https://example.com/a"});
        assert_eq!(said("claude-in-chrome navigate", page.clone()), of("Chrome", "https://example.com/a"));
        assert_eq!(said("playwright browser_navigate", page), of("Playwright's browser", "https://example.com/a"));
        let press = json!({"element": "Send button", "ref": "e4"});
        assert_eq!(said("playwright browser_click", press), of("Playwright's browser", "Send button"));
        assert_eq!(
            said("playwright_browser_take_screenshot", json!({})),
            of("Playwright's browser", "take screenshot")
        );
        // What it types can be a secret.
        assert_eq!(said("chrome-devtools fill", json!({"value": "hunter2"})), of("Chrome", "fill"));
        assert_eq!(said("computer-use open_application", json!({"app": "Notes"})), of(computer(), "Notes"));
        assert_eq!(said("linear get_issue", json!({"url": "https://example.com"})), None);
    }

    #[test]
    fn a_script_of_codex_says_what_it_has_in_hand() {
        let mut had = None;
        let mut said = |code: &str, title: &str| {
            let (tool, on) = scripted(&json!({"code": code, "title": title}), &mut had);
            let Tool::Other(who) = tool else { panic!("{tool:?}") };
            (who, on)
        };
        let is = |who: &str, on: &str| (who.to_owned(), on.to_owned());
        assert_eq!(said("1 + 1", "Counting"), is("JavaScript", "Counting"));
        let opens = r#"const tab = await cua.createBrowserTab("chrome", "https://example.com/a");"#;
        assert_eq!(said(opens, ""), is("Chrome", "https://example.com/a"));
        assert_eq!(said("await tab.click(3)", "Opening the prices"), is("Chrome", "Opening the prices"));
        assert_eq!(said("await cua.getBrowser({ id: 'edge' })", "Looking"), is("Edge", "Looking"));
        for app in ["Notes", "com.apple.Notes", "/System/Applications/Notes.app"] {
            let code = format!("const app = await cua.getApp('{app}')");
            assert_eq!(said(&code, "Writing a list"), is(computer(), "Notes, Writing a list"));
        }
        // Cut in the middle.
        assert_eq!(said("await cua.getApp(\"No", "Goes on"), is(computer(), "Notes, Goes on"));
    }

    #[test]
    fn a_path_is_told_below_the_folder() {
        let folder = Folder(vec!["/work/nova".into()]);
        assert_eq!(folder.below("/work/nova/src/lib.rs"), "src/lib.rs");
        assert_eq!(folder.below("/work/nova"), ".");
        assert_eq!(folder.below("/work/nova-two/a.rs"), "/work/nova-two/a.rs");
        assert_eq!(folder.below("src/lib.rs"), "src/lib.rs");
        assert_eq!(folder.below("/żółć"), "/żółć");
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_path_is_told_below_the_folder() {
        let folder = Folder(vec!["C:/Work/Nova".into()]);
        assert_eq!(folder.below("c:\\work\\nova\\src\\lib.rs"), "src/lib.rs");
        assert_eq!(folder.below("\\\\?\\C:\\Work\\Nova\\a"), "a");
    }

    #[test]
    fn a_command_is_told_by_its_tests_its_exit_or_its_lines() {
        assert_eq!(ran("ls", "a\nb\n", Some(0)), "2 lines");
        assert_eq!(ran("true", "", None), "no output");
        assert_eq!(ran("make", "oh no", Some(3)), "exit 3");
        assert_eq!(ran("npm test && npm run build", "Tests: 2 failed, 2 total\nThe build failed", Some(1)), "2 failed");
        let cargo = "test result: ok. 40 passed; 0 failed; 0 ignored\n\ntest result: ok. 8 passed; 0 failed";
        assert_eq!(ran("cargo test", cargo, Some(0)), "48 passed");
        assert_eq!(
            ran("cargo nextest run", "Summary [0.1s] 5 tests run: 3 passed, 2 failed, 0 skipped", Some(100)),
            "2 failed, 3 passed"
        );
        assert_eq!(ran("npx vitest run", "Test Files  2 passed (2)\n     Tests  9 passed (9)", Some(0)), "9 passed");
        assert_eq!(ran("npm test", "the exam was passed", Some(0)), "1 line");
    }

    /// The owner saw "1 failed" in red at a command that had read an old log with `tail`, and nothing had failed.
    #[test]
    fn what_an_old_log_says_of_tests_is_not_what_came_of_reading_it() {
        let log = "FAIL src/pay.test.ts\nTests: 1 failed, 3 passed";
        assert_eq!(ran("tail -5 old.log", log, Some(0)), "2 lines");
        assert_eq!(ran("grep -c failed old.log", log, Some(2)), "exit 2");
        for runs in ["npm test 2>&1 | tail -5", "npm run coverage | tail -5", "bash all.sh", ""] {
            assert_eq!(ran(runs, log, Some(0)), "1 failed, 3 passed", "{runs}");
        }
    }

    /// Lines as these programs print them. "47 passed" under "1 failed" is not all of it.
    #[test]
    fn a_failure_that_was_counted_is_not_lost_under_a_later_count() {
        for (program, out, says) in [
            (
                "playwright",
                "  1 failed\n    [chromium] › till.spec.ts:9:1 › rounds ───\n  47 passed (12.3s)",
                "1 failed, 47 passed",
            ),
            ("playwright", "  1 flaky\n  2 timed out\n  3 skipped\n  40 passed (31.0s)", "2 failed, 40 passed"),
            (
                "pytest",
                "ERROR tests/till.py - ImportError: no tax\n==== 3 passed, 1 error in 0.50s ====",
                "1 failed, 3 passed",
            ),
            ("pytest", "==== 1 failed, 8 passed, 2 warnings, 2 errors in 1.02s ====", "3 failed, 8 passed"),
            ("pytest", "!!!! Interrupted: 1 error during collection !!!!\n==== 1 error in 0.12s ====", "1 failed"),
            (
                "vitest",
                " Test Files  1 failed | 2 passed (3)\n      Tests  9 passed (9)\n   Duration  1.20s",
                "1 failed, 9 passed",
            ),
            (
                "vitest",
                " Test Files  2 passed (2)\n      Tests  9 passed (9)\n     Errors  1 error",
                "1 failed, 9 passed",
            ),
            (
                "vitest",
                " Test Files  1 failed | 1 passed (2)\n      Tests  2 failed | 7 passed (9)",
                "2 failed, 7 passed",
            ),
            (
                "jest",
                "Test Suites: 1 failed, 2 passed, 3 total\nTests:       12 passed, 12 total",
                "1 failed, 12 passed",
            ),
            ("mocha", "  12 passing (40ms)\n  2 failing\n\n  1) till rounds:", "2 failed, 12 passed"),
            ("two", "Tests: 2 failed, 3 passed, 5 total\n\nTests: 9 passed, 9 total", "2 failed, 9 passed"),
            (
                "nextest",
                "     Summary [   1.2s] 9 tests run: 7 passed, 1 failed, 1 timed out, 0 skipped",
                "2 failed, 7 passed",
            ),
            (
                "cargo",
                "test result: FAILED. 7 passed; 1 failed; 0 ignored\n\ntest result: ok. 4 passed; 0 failed",
                "1 failed, 11 passed",
            ),
        ] {
            assert_eq!(ran("npm test", out, Some(0)), says, "{program}: {out}");
        }
        // pytest without its frame, and what others count.
        assert_eq!(ran("pytest", "1 error in 0.12s", Some(1)), "1 failed");
        for out in ["2 errors in 3 files", "✖ 3 problems (2 errors, 1 warning)", "1 error generated."] {
            assert_eq!(ran("npm test", out, Some(1)), "exit 1", "{out}");
        }
        // The name of a test is no count.
        let names =
            " ✓ 2 failed payments are shown\n ✓ says 3 errors\n Test Files  1 passed (1)\n      Tests  2 passed (2)";
        assert_eq!(ran("npx vitest run", names, Some(0)), "2 passed");
    }

    #[test]
    fn where_no_test_was_found_that_is_said() {
        for out in [
            "?   \tshop\t[no test files]\n?   \tshop/till\t[no test files]",
            "ok  \tshop\t0.01s [no tests to run]",
            "No tests found, exiting with code 0",
            "Error: No tests found",
            "No test files found, exiting with code 0",
            "collected 0 items\n\n==== no tests ran in 0.01s ====",
        ] {
            assert_eq!(ran("npm test", out, Some(0)), "no tests", "{out}");
            assert_eq!(ran("cat old.log", out, Some(0)), lines(out), "{out}");
        }
        assert_eq!(
            ran("go test ./...", "ok  \tshop\t0.01s\n?   \tshop/till\t[no test files]", Some(0)),
            "2 lines",
            "some ran"
        );
        assert_eq!(
            ran("cargo test", "running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 9 filtered out", Some(0)),
            "0 passed"
        );
    }

    #[test]
    fn changed_lines_are_counted() {
        assert_eq!(patch("@@ -1,2 +1,3 @@\n one\n-two\n+three\n+four\n"), Changes { files: 1, added: 2, removed: 1 });
        assert_eq!(differ("a\nb\nc\nd\n", "a\nx\nc\ny\nd\n"), Changes { files: 1, added: 2, removed: 1 });
        assert_eq!(differ("", "one\ntwo\n"), Changes { files: 1, added: 2, removed: 0 });
        assert_eq!(differ("same", "same"), Changes { files: 1, added: 0, removed: 0 });
    }

    #[test]
    fn what_a_call_gave_is_kept_short_and_says_what_is_missing() {
        assert_eq!(said("\u{1b}[32mok\u{1b}[0m\n10%\r90%\r100%\r\ndone \u{b7}\n"), "ok\n100%\ndone \u{b7}");
        let long: String = (0..2_000).map(|n| format!("line {n}\n")).collect();
        let (end, start) = (said(&long), found(&long));
        assert!(end.len() < 4_200 && end.starts_with("…\nline ") && end.ends_with("line 1999"), "{end}");
        assert!(start.len() < 4_200 && start.starts_with("line 0\n") && start.ends_with("\n…"), "{start}");
        assert_eq!([part(Some(20), Some(41), Some(300)), part(Some(1), Some(9), Some(9))], ["Lines 20 to 60", ""]);
    }

    /// "The live place shows the output as it comes, in the colours that the program gives it" (LEAD, 30 December, 23:01, #730).
    #[test]
    fn the_last_lines_keep_the_colours_of_their_program() {
        let of = |text: &str| inked(text).join("|").replace('\u{1b}', "^");
        assert_eq!(of("ok\ndone"), "", "it gave none");
        assert_eq!(of("\u{1b}[1mthick\u{1b}[0m\u{1b}[2K\n"), "", "no colour");
        assert_eq!(of("\u{1b}[32m✓\u{1b}[39m adds up\n\u{1b}[90m  3 ms\u{1b}[0m\n"), "^2✓^0 adds up|^8  3 ms");
        assert_eq!(
            of("\u{1b}[31mone\n\ntwo\u{1b}[m three"),
            "^1one|^1two^0 three",
            "a colour goes on in the next line"
        );
        assert_eq!(of("\u{1b}[31m10%\r\u{1b}[32m90%\r\n"), "^290%", "the last state of a line");
        assert_eq!(of("\u{1b}[1;91;41mFAIL\u{1b}[0m a"), "^1FAIL^0 a");
        assert_eq!(of("\u{1b}[38;5;208ma\u{1b}[38;2;90;200;90mb\u{1b}[48;5;1mc\u{1b}[38;5;244md"), "^3a^2bc^8d");
        assert_eq!(of("\u{1b}[38;5m\u{1b}[38;2mx\u{1b}[31my\u{1b}["), "x^1y", "half of one");
        let long: String = (0..100).map(|n| format!("\u{1b}[33mline {n}\u{1b}[0m\n")).collect();
        assert_eq!(of(&long), "^3line 95|^3line 96|^3line 97|^3line 98|^3line 99");
        // What is there without them is what `said` keeps.
        let text = "\u{1b}[32mPASS\u{1b}[0m a.ts  \r\n\n 10%\r\u{1b}[31m 2 failed\u{1b}[0m\n";
        let bare =
            |line: &String| nova_model::inks(line).iter().map(|it| it.1).collect::<String>().trim_end().to_owned();
        let plain: Vec<_> = said(text).lines().map(|it| it.trim_end().to_owned()).filter(|it| !it.is_empty()).collect();
        assert_eq!(inked(text).iter().map(bare).collect::<Vec<_>>(), plain);
    }

    #[test]
    fn a_change_is_the_lines_it_took_and_gave() {
        let diff = "--- a/x\n+++ b/x\n@@ -7,2 +7,3 @@ fn x()\n one\n-two\n+three\n";
        assert_eq!(hunks(diff), "@@ Line 7\n one\n-two\n+three");
        assert_eq!(became("a\nb\nc\nd\ne\n", "a\nb\nx\nd\ne\n"), "@@ Line 1\n a\n b\n-c\n+x\n d\n e");
        assert_eq!(became("", "one\ntwo\n"), "+one\n+two");
        assert!(became("", &"a long line of it\n".repeat(1_000)).ends_with("\n@@ And more"));
    }

    #[test]
    fn a_picture_goes_along_and_any_other_file_is_named() {
        let folder = tempfile::tempdir().unwrap();
        let [picture, other] = ["a.PNG", "b.txt"].map(|name| folder.path().join(name));
        [&picture, &other].into_iter().for_each(|file| fs::write(file, "x").unwrap());
        let (text, images) = with_images("See".into(), &[picture, other.clone()], true);
        assert_eq!(images, [json!({"type": "image", "mimeType": "image/png", "data": "eA=="})]);
        assert_eq!(text, format!("See\n\nFiles:\n- {}", other.display()));
    }

    #[test]
    fn half_a_character_waits_for_the_other_half() {
        let text = |line: &str| parse(line.as_bytes()).unwrap()["t"].as_str().unwrap().to_owned();
        let mut halves = Halves::default();
        assert_eq!(halves.join("a", &text(r#"{"t":"crab \ud83e"}"#)), "crab ");
        assert_eq!(halves.join("a", &text(r#"{"t":"\udd80!"}"#)), "🦀!");
        assert_eq!(halves.join("a", &text(r#"{"t":"\ud83e"}"#)), "");
        assert_eq!(halves.join("b", &text(r#"{"t":"\udd80 \\ud83e \ud83e\udd80"}"#)), "\u{fffd} \\ud83e 🦀");
        assert_eq!(parse(b"{\"t\":\"\xff\"}").unwrap()["t"], "\u{fffd}");
        assert_eq!(parse(b"Warning: \\"), None);
    }

    #[test]
    fn a_programs_words_lose_colours_and_odd_signs() {
        assert_eq!(
            plain("\u{1b}[31mERROR\u{1b}[0m You've hit your limit \u{b7} resets 3pm"),
            "ERROR You've hit your limit, resets 3pm"
        );
        assert_eq!(one_line("\n  a long line\nb", 6), "a long…");
    }

    #[test]
    fn a_time_in_words_is_a_number() {
        assert_eq!(time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(time("2027-01-15T08:00:00+00:00"), Some(1_800_000_000_000));
        assert_eq!(time("2027-01-15T09:30:00.123456+01:30"), Some(1_800_000_000_000));
        assert_eq!(time("2028-02-29T23:59:59Z"), Some(1_835_481_599_000));
        for odd in ["", "tomorrow", "2027-01-15", "2027-01-15T08:00:00", "2027-01-15T08:00Z"] {
            assert_eq!(time(odd), None, "{odd:?}");
        }
    }
}
