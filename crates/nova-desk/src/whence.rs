//! Where a sentence of the memory comes from and who had it last, in the words that stand under it. Where the engine does
//! not know something it is left out, so nothing here ever says "unknown".

use crate::{Desk, Sentence, table::day_of, words};
use nova_model::{Came, ItemId, Ms, ThingId, times::HOUR};
use std::{cmp::Reverse, collections::HashMap};

const DAY: Ms = 24 * HOUR;
/// Nobody needed it for so long: that is worth a word.
const IDLE: Ms = 21 * DAY;

/// What waits for the person, and why it does.
pub const WAITS: &str = "Waiting for your yes";
pub const WAITS_WHY: &str =
    "An agent noted this after it had read what others wrote. No agent hears it until you keep it.";

/// A piece of that line.
#[derive(Clone, Debug, PartialEq)]
pub enum Whence {
    Words(String),
    /// "today", "on Tuesday". It goes on by itself.
    Day(Ms),
    /// "3 hours ago", which goes on by itself too.
    Ago(Ms),
    /// A session by its name, and what was said there. A press leads to it.
    Session {
        name: String,
        id: ThingId,
        item: Option<ItemId>,
    },
    /// Where an address leads that was read, and all of it as the engine kept it. One reads that only when one asks.
    Place {
        name: String,
        whole: String,
    },
}

/// The computer in the first address of these words. Who signs in there and what is asked of it are no part of it.
fn place(what: &str) -> Option<String> {
    let ends = |c: char| c.is_whitespace() || "/\\?#\"'`,;)<>".contains(c);
    let host = what.split_once("://")?.1.split(ends).next()?.rsplit('@').next()?;
    (!host.is_empty()).then(|| host.to_lowercase())
}

impl Known {
    /// Under this name it has its place among the panels. Those that always stand on top have none.
    pub fn place(&self) -> Option<&str> {
        match self {
            Self::Waits | Self::New => None,
            Self::You => Some(""),
            Self::Project(name) => Some(name),
        }
    }
}

impl Whence {
    pub fn says(&self, now: Ms, ahead: Ms) -> String {
        match self {
            Self::Words(it) => it.clone(),
            Self::Day(at) => words::on_day(*at, now, ahead),
            Self::Ago(at) => words::used_ago(*at, now, ahead),
            Self::Session { name, .. } | Self::Place { name, .. } => name.clone(),
        }
    }
}

/// When these words of the person were said: their name has the time in it. The sentence is made later, when the talk rests.
fn said_at(item: Option<ItemId>, made: Ms) -> Option<Ms> {
    let (seconds, nanos) = item?.0.get_timestamp()?.to_unix();
    let at = seconds as Ms * 1_000 + Ms::from(nanos / 1_000_000);
    (0 < at && at <= made).then_some(at)
}

impl Desk {
    /// Without a name it says nothing, and nothing leads there.
    fn of_session(&self, id: ThingId, item: Option<ItemId>) -> Option<Whence> {
        let name = self.thing(id).map(|it| it.name.as_str()).filter(|name| !name.is_empty())?;
        Some(Whence::Session { name: name.to_owned(), id, item })
    }

    /// The line under a sentence. `project`: what it is only for, where its place does not say so already.
    pub fn whence(&self, it: &Sentence, project: Option<&str>) -> Vec<Whence> {
        let words = |it: &str| Whence::Words(it.into());
        let mut all = match it.from {
            None => vec![words("You wrote it "), Whence::Day(it.made)],
            Some(_) if it.learned => {
                vec![words("From what you said "), Whence::Day(said_at(it.said, it.made).unwrap_or(it.made))]
            }
            Some(_) => vec![words("Noted "), Whence::Day(it.made)],
        };
        if let Some(from) = it.from
            && let Some(session) = self.of_session(from, it.said)
        {
            // One talks with Nova, and works in a session.
            let before = match self.is_nova(from) {
                true if it.learned => " to ",
                true => " by ",
                false => " in ",
            };
            all.extend([words(before), session]);
        }
        match &it.came {
            Came::Found { file, .. } => all.push(words(&format!(" from {file}"))),
            Came::Outside { what, .. } => {
                all.push(words(", after it had read "));
                all.push(match place(what).filter(|name| name != what) {
                    Some(name) => Whence::Place { name, whole: what.clone() },
                    None => words(what),
                });
            }
            Came::Here => {}
        }
        if let Some(project) = project {
            all.push(words(&format!(", for {project}")));
        }
        all.push(words("."));
        if !it.counts() {
            return all;
        }
        match it.by {
            // The name of one session stands there once.
            Some(by) if it.from == Some(by) && !self.is_nova(by) && self.of_session(by, None).is_some() => {
                all.extend([words(" Used there "), Whence::Ago(it.used), words(".")]);
            }
            Some(by) => {
                all.extend([words(" Used "), Whence::Ago(it.used)]);
                if let Some(session) = self.of_session(by, None) {
                    all.extend([words(" by "), session]);
                }
                all.push(words("."));
            }
            None if self.now - it.made > IDLE => all.push(words(" No session has had it yet.")),
            None => {}
        }
        all
    }

    /// It came in these seven days, of which today is the last.
    pub fn came_lately(&self, it: &Sentence) -> bool {
        self.lately(it.made)
    }

    /// Within these seven days.
    pub fn lately(&self, at: Ms) -> bool {
        day_of(self.now, self.ahead) - day_of(at, self.ahead) < 7
    }

    /// The page of the memory from top to bottom, as far as every typed word is in a sentence: what waits for the person's
    /// yes, which only they can give, then what is new, what is about them, and each project.
    pub fn remembers(&self, find: &str) -> Vec<(Known, Vec<Sentence<'_>>)> {
        let find = find.to_lowercase();
        let fits = |it: &Sentence| {
            let text = it.text.to_lowercase();
            find.split_whitespace().all(|word| text.contains(word))
        };
        // A thousand sentences are of a few projects.
        let mut names = HashMap::<&str, &str>::new();
        let mut all = vec![(Known::Waits, vec![]), (Known::New, vec![]), (Known::You, vec![])];
        for it in self.memories().into_iter().filter(fits) {
            let of = match it.folder_words() {
                _ if !it.counts() => Known::Waits,
                _ if self.came_lately(&it) => Known::New,
                Some(folder) => {
                    Known::Project((*names.entry(folder).or_insert_with(|| self.project_name(folder))).to_owned())
                }
                None => Known::You,
            };
            match all.iter_mut().find(|(group, _)| *group == of) {
                Some((_, rows)) => rows.push(it),
                None => all.push((of, vec![it])),
            }
        }
        all.retain(|(_, rows)| !rows.is_empty());
        // Those of one project can be kept on two computers, and what is new is of all of them.
        for (_, rows) in &mut all {
            rows.sort_by_key(|it| Reverse((it.made, it.id)));
        }
        all
    }

    /// As it is called here, else as its folder. A project without a folder of the person has one of its own, named by its id.
    pub fn project_name<'a>(&'a self, folder: &'a str) -> &'a str {
        let last = folder.rsplit(['/', '\\']).next().unwrap_or(folder);
        // The engine of a Windows computer keeps it in small letters, see `key` in tools.rs.
        let plain = |it: &str| it.replace('/', "\\").to_lowercase();
        let is = |it: &str| it == folder || folder.contains('\\') && plain(it) == folder;
        let same = |it: &crate::Project| it.folder.is_some_and(is) || it.id.to_string() == last;
        self.projects().into_iter().find(same).map_or(last, |it| it.name)
    }
}

/// A part of that page.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Known {
    Waits,
    New,
    You,
    Project(String),
}

impl Known {
    pub fn name(&self) -> &str {
        match self {
            Self::Waits => WAITS,
            Self::New => "New this week",
            Self::You => "You",
            Self::Project(name) => name,
        }
    }
}
