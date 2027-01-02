//! What git says is different between two trees, as files, parts and lines.

use crate::{
    git::{Result, no},
    lines::{self, Run},
    out::NOTHING,
    pairs::{self, Ways},
    repo::Repo,
};
use nova_model::{
    NoCode,
    changes::{Became, Holds, Is, Line},
};
use std::{collections::HashMap, ops::Range};
use uuid::Uuid;

/// Longer lines are cut where a person reads them, never where they are kept or dropped.
const LONG: usize = 2_000;
pub const LINK: &str = "120000";
const REPOSITORY: &str = "160000";

/// Git knows how a function begins in these languages, if one tells it which file is what. The name of the file that does.
pub const KINDS: &str = "kinds";
pub const OF_FILES: &str = "\
*.rs diff=rust\n*.py diff=python\n*.[ch] diff=cpp\n*.cc diff=cpp\n*.cpp diff=cpp\n*.hpp diff=cpp\n*.cs diff=csharp\n\
*.css diff=css\n*.go diff=golang\n*.java diff=java\n*.kt diff=kotlin\n*.php diff=php\n*.rb diff=ruby\n*.sh diff=bash\n\
*.md diff=markdown\n*.[jt]s diff=script\n*.[jt]sx diff=script\n*.mjs diff=script\n*.vue diff=script\n";
const SCRIPT: &str = "diff.script.xfuncname=!^[ \t]*(if|for|while|switch|catch|return|else)[^A-Za-z0-9_$]\n\
^[ \t]*((export|default|async|static|public|private|protected|abstract)[ \t]+)*\
((function|class|interface|enum|type)[ \t*].*|(const|let)[ \t]+[A-Za-z0-9_$]+[ \t]*=.*=>.*|[A-Za-z0-9_$]+\\([^=]*\\{)$";

pub struct Patch {
    text: Vec<u8>,
    pub rows: Vec<Row>,
    pub files: Vec<File>,
    /// Rows that only moved, each with the one at the other place.
    moved: HashMap<usize, usize>,
}

impl Patch {
    /// So many bytes it has in memory, about.
    pub fn holds(&self) -> usize {
        let moved = self.moved.capacity() * size_of::<(usize, usize)>();
        self.text.capacity()
            + self.rows.capacity() * size_of::<Row>()
            + self.files.capacity() * size_of::<File>()
            + moved
    }
}

pub struct Row {
    /// Where its words are, without the end of the line.
    at: Range<u32>,
    pub is: Is,
    /// Its number, before for one that was removed, else now.
    pub n: u32,
    /// The file ends here without a new line.
    pub open_end: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Side {
    pub mode: String,
    pub id: String,
}

#[derive(Debug)]
pub struct File {
    pub path: String,
    pub was: Option<String>,
    pub became: Became,
    pub holds: Holds,
    pub old: Option<Side>,
    pub new: Option<Side>,
    pub parts: Vec<Hunk>,
    /// Without the lines that only moved. Those that came here from another file and those that went there count once.
    pub added: u32,
    pub removed: u32,
    pub moved: u32,
    /// Names what became of it when there are no parts.
    pub id: String,
}

#[derive(Debug)]
pub struct Hunk {
    pub id: String,
    pub old: u32,
    pub new: u32,
    /// Places in `Patch::rows`.
    pub rows: Range<usize>,
    pub added: u32,
    pub removed: u32,
    pub inside: String,
}

impl File {
    /// The path before.
    pub fn from(&self) -> &str {
        self.was.as_deref().unwrap_or(&self.path)
    }

    pub fn rows(&self) -> Range<usize> {
        match (self.parts.first(), self.parts.last()) {
            (Some(first), Some(last)) => first.rows.start..last.rows.end,
            _ => 0..0,
        }
    }
}

fn hash(parts: &[&[u8]]) -> String {
    let mut all = vec![];
    for part in parts {
        all.extend((part.len() as u64).to_le_bytes());
        all.extend(*part);
    }
    Uuid::new_v5(&Uuid::NAMESPACE_OID, &all).simple().to_string()
}

/// One file of `--raw -z`: what happened to it in git's letter, where it was and is, and what was and is there.
pub struct Raw {
    how: char,
    from: String,
    pub path: String,
    pub sides: [Option<Side>; 2],
}

/// Takes them from the front: `:100644 100644 <id> <id> R090`, the path, and of one that moved the new path.
pub fn raw(out: &mut &[u8]) -> Vec<Raw> {
    let mut all = vec![];
    while out.starts_with(b":") {
        let mut next = || {
            let (field, rest) = out.split_at(out.iter().position(|b| *b == 0).unwrap_or(out.len()));
            *out = rest.get(1..).unwrap_or_default();
            String::from_utf8_lossy(field).into_owned()
        };
        let (about, from) = (next(), next());
        let [old, new, was, is, how] = about[1..].split(' ').collect::<Vec<_>>()[..] else { break };
        let path = if how.starts_with('R') { next() } else { from.clone() };
        let side = |mode: &str, id: &str| (mode != "000000").then(|| Side { mode: mode.into(), id: id.into() });
        all.push(Raw { how: how.chars().next().unwrap_or('M'), from, path, sides: [side(old, was), side(new, is)] });
    }
    all
}

/// `@@ -1,2 +3,4 @@ inside`
fn head_of(line: &[u8]) -> Option<([u32; 4], String)> {
    let line = String::from_utf8_lossy(line);
    let (ranges, inside) = line.strip_prefix("@@ -")?.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let two = |range: &str| {
        let (at, count) = range.split_once(',').unwrap_or((range, "1"));
        Some((at.parse::<u32>().ok()?, count.parse::<u32>().ok()?))
    };
    let ((old, olds), (new, news)) = (two(old)?, two(new)?);
    // With no lines the number is the one before.
    let old = if olds == 0 { old + 1 } else { old };
    let new = if news == 0 { new + 1 } else { new };
    Some(([old, olds, new, news], inside.trim().to_owned()))
}

/// What the first change of a part stands in. Git names what stands above all that it shows, often the function before.
fn stands_in(text: &[u8], rows: &[Row]) -> Option<String> {
    let first = rows.iter().position(|r| r.is != Is::Same)?;
    let words = |r: &Row| &text[r.at.start as usize..r.at.end as usize];
    let names = |r: &&Row| words(r).first().is_some_and(|b| b.is_ascii_alphabetic() || b"_$".contains(b));
    let change = rows[first..].iter().take_while(|r| r.is != Is::Same);
    let new = change.clone().find(|r| r.is == Is::Added && !words(r).trim_ascii().is_empty()).or(change.clone().next());
    let it = new.filter(names).or_else(|| rows[..first].iter().rev().find(names))?;
    Some(String::from_utf8_lossy(words(it)).trim().chars().take(80).collect())
}

pub fn is_picture(path: &str) -> bool {
    let end = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(end.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico")
}

fn file_of(it: Raw) -> File {
    let became = match it.how {
        'A' => Became::New,
        'D' => Became::Gone,
        'R' => Became::Moved,
        'T' => Became::OtherKind,
        _ => Became::Changed,
    };
    let holds = if it.sides.iter().flatten().any(Side::is_repository) { Holds::Repository } else { Holds::Text };
    let of =
        |side: &Option<Side>| side.as_ref().map_or(["000000", NOTHING], |it| [&it.mode, &it.id]).map(str::to_owned);
    let ([old_mode, old_id], [new_mode, new_id]) = (of(&it.sides[0]), of(&it.sides[1]));
    let id = hash(&[&it.path, &old_mode, &old_id, &new_mode, &new_id].map(|it| it.as_bytes()));
    let was = (became == Became::Moved).then_some(it.from);
    let [old, new] = it.sides;
    File { path: it.path, was, became, holds, old, new, parts: vec![], added: 0, removed: 0, moved: 0, id }
}

impl Patch {
    /// Places of the lines of a part that came or went.
    pub fn changed(&self, part: &Hunk) -> Vec<u32> {
        (0..).zip(&self.rows[part.rows.clone()]).filter(|(_, row)| row.is != Is::Same).map(|(n, _)| n).collect()
    }

    pub fn between(repo: &Repo, old: &str, new: &str) -> Result<Self> {
        let names = format!("core.attributesFile={}", repo.own.join(KINDS).display());
        let ask = |find: &str, new: &str| {
            let ask = "diff-tree -r --raw -p -z --full-index --histogram -U3 --no-color --no-ext-diff --no-textconv \
                       --submodule=short";
            let ask = ["-c", &names, "-c", SCRIPT].into_iter().chain(ask.split(' ')).chain(find.split(' '));
            repo.mine.run(&ask.chain([old, new]).collect::<Vec<_>>(), b"")
        };
        // Git gives up at more than so many, and says each of them twice then: here it went, there it came.
        let text = ask(&format!("--find-renames -l{}", pairs::FEW), new)?;
        if !pairs::too_many(&raw(&mut &text[..])) {
            return Self::read(text, None);
        }
        let all = repo.mine.run(&["diff-tree", "-r", "--raw", "-z", "--no-renames", old, new], b"")?;
        // What was paired stands at one path in both trees.
        let Some((ways, tree)) = pairs::pairs(repo, new, &raw(&mut &all[..]))? else { return Self::read(text, None) };
        Self::read(ask("--no-renames", &tree)?, Some(&ways))
    }

    /// `ways`: those that moved and stand at their old path here.
    fn read(text: Vec<u8>, ways: Option<&Ways>) -> Result<Self> {
        if u32::try_from(text.len()).is_err() {
            return no(NoCode::Failed, "This change is too large to show.");
        }
        let mut rest = &text[..];
        let mut all = raw(&mut rest);
        if let Some(ways) = ways {
            let mut same: HashMap<_, _> = ways.iter().collect();
            for it in &mut all {
                if let Some((path, _)) = same.remove(&it.path) {
                    (it.how, it.path) = ('R', path.clone());
                }
            }
            // With the same bytes at the same path git does not name them. They have no lines, so they may stand behind.
            all.extend(same.into_iter().map(|(from, (path, sides))| Raw {
                how: 'R',
                from: from.clone(),
                path: path.clone(),
                sides: sides.clone(),
            }));
        }
        let files = all.into_iter().map(file_of).collect();
        // One more zero parts them from the lines.
        let mut at = (text.len() - rest.len() + 1).min(text.len());
        let mut it = Self { text: vec![], rows: vec![], files, moved: HashMap::new() };
        let mut next = || {
            let start = at;
            let rest = text.get(start..).filter(|r| !r.is_empty())?;
            let end = rest.iter().position(|b| *b == b'\n').map_or(text.len(), |e| start + e);
            at = end + 1;
            Some(start..end)
        };
        // A file that is now of another kind has two sections: the old one goes, the new one comes.
        let (mut file, mut twice) = (None, false);
        while let Some(line) = next() {
            let words = &text[line.clone()];
            if words.starts_with(b"diff --git ") {
                let again = twice;
                twice = false;
                if !again {
                    let here = file.map_or(0, |f: usize| f + 1);
                    file = Some(here);
                    twice = it.files.get(here).is_some_and(|f| f.became == Became::OtherKind);
                }
            } else if words.starts_with(b"Binary files ") {
                if let Some(f) = file.and_then(|f| it.files.get_mut(f)) {
                    f.holds = if is_picture(&f.path) { Holds::Picture } else { Holds::Binary };
                }
            } else if let Some(([old, olds, new, news], inside)) = head_of(words) {
                let Some(f) = file.and_then(|f| it.files.get_mut(f)) else { continue };
                let (mut was, mut is) = (old, new);
                let from = it.rows.len();
                while was < old + olds || is < new + news {
                    let Some(line) = next() else { break };
                    let kind = text.get(line.start).copied();
                    if kind == Some(b'\\') {
                        it.rows.last_mut().into_iter().for_each(|r| r.open_end = true);
                        continue;
                    }
                    let (is_, n) = match kind {
                        Some(b'+') => (Is::Added, is),
                        Some(b'-') => (Is::Removed, was),
                        _ => (Is::Same, is),
                    };
                    was += u32::from(is_ != Is::Added);
                    is += u32::from(is_ != Is::Removed);
                    let at = (line.start + 1).min(line.end) as u32..line.end as u32;
                    it.rows.push(Row { at, is: is_, n, open_end: false });
                }
                let rows = from..it.rows.len();
                let inside = stands_in(&text, &it.rows[rows.clone()]).unwrap_or(inside);
                f.parts.push(Hunk { id: String::new(), old, new, rows, added: 0, removed: 0, inside });
            } else if words.starts_with(b"\\") {
                it.rows.last_mut().into_iter().for_each(|r| r.open_end = true);
            }
        }
        it.text = text;
        if ways.is_some() {
            it.files.sort_by(|a, b| a.path.cmp(&b.path));
        }
        it.name_parts();
        it.count();
        // It may stay for a while, and both grew in steps that double them.
        it.text.shrink_to_fit();
        it.rows.shrink_to_fit();
        Ok(it)
    }

    /// The bytes that it takes in memory, as far as they grow with the change.
    pub fn size(&self) -> usize {
        self.text.len() + self.rows.len() * size_of::<Row>() + self.moved.len() * 2 * size_of::<(usize, usize)>()
    }

    fn count(&mut self) {
        let mut all: Vec<_> = self.rows.iter().map(|row| (0, row.is, self.words(row))).collect();
        for (nth, part) in self.files.iter().flat_map(|file| &file.parts).enumerate() {
            all[part.rows.clone()].iter_mut().for_each(|it| it.0 = nth);
        }
        self.moved = lines::moved(&all);
        for file in &mut self.files {
            let here = file.rows();
            for part in &mut file.parts {
                for at in part.rows.clone() {
                    match (self.rows[at].is, self.moved.get(&at)) {
                        (Is::Same, _) => {}
                        (Is::Added, None) => part.added += 1,
                        (Is::Removed, None) => part.removed += 1,
                        (Is::Removed, Some(there)) if here.contains(there) => {}
                        _ => file.moved += 1,
                    }
                }
                (file.added, file.removed) = (file.added + part.added, file.removed + part.removed);
            }
        }
    }

    fn name_parts(&mut self) {
        let mut files = std::mem::take(&mut self.files);
        for file in &mut files {
            let mut seen = std::collections::HashMap::<String, u32>::new();
            for part in &mut file.parts {
                let mut all = vec![];
                for row in &self.rows[part.rows.clone()] {
                    all.extend([b" +-"[row.is as usize], u8::from(row.open_end)]);
                    all.extend(self.words(row));
                    all.push(b'\n');
                }
                let id = hash(&[file.path.as_bytes(), &all]);
                let nth = seen.entry(id.clone()).or_default();
                *nth += 1;
                part.id = if *nth == 1 { id } else { format!("{id}-{nth}") };
            }
        }
        self.files = files;
    }

    pub fn runs(&self, part: &Hunk) -> Vec<(Is, u32)> {
        let runs = self.rows[part.rows.clone()].chunk_by(|a, b| a.is == b.is);
        runs.map(|run| (run[0].is, run.len() as u32)).collect()
    }

    /// The words of a line, without its end.
    pub fn words(&self, row: &Row) -> &[u8] {
        &self.text[row.at.start as usize..row.at.end as usize]
    }

    pub fn moved(&self) -> &HashMap<usize, usize> {
        &self.moved
    }

    /// Where it is at the other place, said at the first line of what moved together.
    fn other(&self, at: usize) -> Option<String> {
        let there = *self.moved.get(&at)?;
        if at > 0 && there > 0 && self.moved.get(&(at - 1)) == Some(&(there - 1)) {
            return Some(String::new());
        }
        let file = self.files.iter().find(|file| file.rows().contains(&there))?;
        let path = if self.rows[there].is == Is::Removed { file.from() } else { &file.path };
        Some(format!("{path}:{}", self.rows[there].n))
    }

    /// Lines for a person to read. `kept` is asked for places in `rows`.
    pub fn lines(&self, rows: Range<usize>, kept: impl Fn(usize) -> bool) -> Vec<Line> {
        let mut out: Vec<Line> = rows
            .clone()
            .map(|at| {
                let row = &self.rows[at];
                let all = String::from_utf8_lossy(self.words(row));
                let (text, cut) = part(all.strip_suffix('\r').unwrap_or(&all), 0);
                let (kept, moved) = (kept(at), self.other(at));
                Line { is: row.is, n: row.n, text, cut, marks: vec![], open_end: row.open_end, kept, moved }
            })
            .collect();
        mark_inside(&mut out);
        out
    }
}

/// As much of a line as one reads from there on, and how many letters it has before that and after it.
fn part(line: &str, from: usize) -> (String, u32) {
    let (before, line) = line.split_at(from);
    let (text, after) = line.split_at(line.floor_char_boundary(LONG));
    let dots = if from > 0 { "…" } else { "" };
    (format!("{dots}{text}"), before.chars().chain(after.chars()).count() as u32)
}

/// From where one reads a line that is beside another one: from its beginning, or from shortly before the first letter that is
/// another one, where that lies behind what one reads.
fn apart(line: &str, other: &str) -> usize {
    const BEFORE: usize = 100;
    let same = line.bytes().zip(other.bytes()).take_while(|(a, b)| a == b).count();
    let whole = line.len().max(other.len()) <= LONG;
    if whole || same + BEFORE < LONG { 0 } else { line.floor_char_boundary(same - BEFORE) }
}

/// In a run of removed lines followed by as many added ones, line by line what is different inside.
fn mark_inside(lines: &mut [Line]) {
    let mut at = 0;
    while at < lines.len() {
        let run = |from: usize, is: Is| lines[from..].iter().take_while(|l| l.is == is).count();
        let gone = run(at, Is::Removed);
        let came = run(at + gone, Is::Added);
        if gone == came && gone > 0 && gone <= 200 {
            for i in at..at + gone {
                let (old, new) = differ(&lines[i].text, &lines[i + gone].text);
                (lines[i].marks, lines[i + gone].marks) = (old, new);
            }
        }
        at += (gone + came).max(1);
    }
}

/// Words, runs of blanks, and each other letter by itself.
fn tokens(line: &str) -> Vec<&str> {
    let kind = |c: char| (c.is_alphanumeric() || c == '_', c.is_whitespace());
    let (mut out, mut from, mut last) = (vec![], 0, (false, false));
    for (at, c) in line.char_indices() {
        if at > 0 && (kind(c) != last || last == (false, false)) {
            out.push(&line[from..at]);
            from = at;
        }
        last = kind(c);
    }
    if from < line.len() {
        out.push(&line[from..]);
    }
    out
}

type Marks = Vec<(u32, u32)>;

/// Bytes that are different in two lines. Nothing when they have little in common: then all of it is new.
pub fn differ(old: &str, new: &str) -> (Marks, Marks) {
    let (a, b) = (tokens(old), tokens(new));
    let Some(runs) = lines::runs(&a, &b) else { return (vec![], vec![]) };
    let (mut olds, mut news): (Marks, Marks) = (vec![], vec![]);
    let (mut a, mut b, mut x, mut y, mut same) = (a.iter(), b.iter(), 0, 0, 0);
    let long = |all: &mut std::slice::Iter<&str>, n| all.take(n).map(|it| it.len() as u32).sum::<u32>();
    for run in runs {
        match run {
            Run::Same(n) => {
                same += a.clone().take(n).map(|it| it.trim().len()).sum::<usize>();
                (x, y) = (x + long(&mut a, n), y + long(&mut b, n));
            }
            Run::Removed(n) => {
                let to = x + long(&mut a, n);
                olds.push((std::mem::replace(&mut x, to), to));
            }
            Run::Added(n) => {
                let to = y + long(&mut b, n);
                news.push((std::mem::replace(&mut y, to), to));
            }
        }
    }
    if same * 3 < old.trim().len().max(new.trim().len()) { (vec![], vec![]) } else { (olds, news) }
}

/// The lines that are not the same in two texts, and two around them. Of two that have nothing in common all.
pub fn compare(old: &str, new: &str) -> Vec<Line> {
    const AROUND: usize = 2;
    let (olds, news): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
    let runs = lines::runs(&olds, &news).unwrap_or_else(|| vec![Run::Removed(olds.len()), Run::Added(news.len())]);
    let (mut all, mut a, mut b) = (vec![], 0, 0);
    let one = |is, text: &[&str], at: usize, other: Option<&str>| {
        let (text, cut) = part(text[at], other.map_or(0, |other| apart(text[at], other)));
        Line { is, n: at as u32 + 1, text, cut, ..Line::default() }
    };
    for (at, run) in runs.iter().enumerate() {
        match *run {
            Run::Same(n) => {
                let (after, before) = (at > 0, at + 1 < runs.len());
                let near = |it: &usize| after && *it < b + AROUND || before && *it + AROUND >= b + n;
                all.extend((b..b + n).filter(near).map(|it| one(Is::Same, &news, it, None)));
                (a, b) = (a + n, b + n);
            }
            Run::Removed(n) => {
                // The first that went is beside the first that came, and so on.
                let came = if let Some(Run::Added(m)) = runs.get(at + 1) { *m } else { 0 };
                all.extend((0..n).map(|i| one(Is::Removed, &olds, a + i, (i < came).then(|| news[b + i]))));
                a += n;
            }
            Run::Added(n) => {
                let went = if let Some(Run::Removed(m)) = runs[..at].last() { *m } else { 0 };
                all.extend((0..n).map(|i| one(Is::Added, &news, b + i, (i < went).then(|| olds[a - went + i]))));
                b += n;
            }
        }
    }
    mark_inside(&mut all);
    all
}

impl Side {
    pub fn is_link(&self) -> bool {
        self.mode == LINK
    }

    pub fn is_repository(&self) -> bool {
        self.mode == REPOSITORY
    }
}
