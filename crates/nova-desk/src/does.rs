//! What one can do, set or go to, by the word that a person would type for it. Its own name comes first.

use nova_model::plugs::{PLUGS, Plug};
use nova_model::{Thing, ThingId};

use crate::{Command, Desk, KEYS, Side, Strip, settings::Setting};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doable {
    Run(Command),
    CloseAll,
    Terminal,
    /// A new one of these.
    New(&'static Plug),
    /// The setting with this key, where it stands.
    Set(&'static str),
    /// One choice of it, by its place among them. It is taken at once.
    Take(&'static str, usize),
    Go(Where),
    /// A new issue where Nova is made.
    Broke,
    /// What of Nova takes how much memory, in a file.
    Weighs,
    /// Which version this is, and whether there is a newer one.
    Updates,
    /// Sessions that other programs began on this computer.
    Import,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    Memory,
    Library,
    Connections,
    /// Passwords, and where one is signed in.
    Vault,
    /// What Nova does by itself.
    Routines,
    Keys,
    /// What a Mac has to allow.
    Mac,
    /// These two of the session one is in.
    Changes,
    Plan,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanDo {
    pub does: Doable,
    pub name: String,
    /// Its keys, or how it is set now.
    pub end: String,
    pub is_key: bool,
}

/// The name of `Doable::Broke`, in the search and in the settings.
pub const BROKE: &str = "Tell us what broke on GitHub";

/// The name of `Doable::Weighs`.
const WEIGHS: &str = "What Nova keeps in memory";

/// The name of `Doable::Import`, wherever one can begin with it.
pub const IMPORT: &str = "Import sessions";

/// They say nothing about what is meant.
const QUIET: [&str; 18] = [
    "a", "an", "the", "my", "to", "in", "on", "of", "for", "with", "how", "change", "set", "please", "where", "are",
    "is", "i",
];

/// Settings of which a choice is found by its own name. What agents may do is not among them: one Enter must not change that.
const TAKEN: [&str; 2] = ["frame", crate::settings::SEARCH];

const PLACES: &[(Where, &str, &str)] = &[
    (Where::Memory, "Memory", "remember remembers knows learned rules facts"),
    (Where::Library, "Library", "made files reports pictures outputs artifacts"),
    (
        Where::Connections,
        "Connections",
        "sign signin login log out logout account accounts github services integrations computers phone devices pair agents skills plugins mcp servers connectors",
    ),
    (Where::Vault, crate::words::VAULT, "passwords password sign signin login logins log out logout websites sites"),
    (Where::Routines, "Routines", "schedule scheduled automations automation cron repeat every daily weekly reminder"),
    (Where::Keys, "Keys", "shortcuts keyboard hotkeys keybindings"),
    #[cfg(target_os = "macos")]
    (Where::Mac, "Computers", "this mac permissions privacy screen recording accessibility microphone"),
];

/// Without those that say nothing, unless there are no others.
pub fn telling(low: &str) -> Vec<&str> {
    let said = || low.split_whitespace();
    let some: Vec<_> = said().filter(|it| !QUIET.contains(it)).collect();
    if some.is_empty() { said().collect() } else { some }
}

const OF_A_SESSION: &[(Where, &str, &str)] = &[
    (Where::Changes, "Changes", "diff review files edited git commit push"),
    (Where::Plan, "Plan", "steps goal todo"),
];

fn others(command: Command) -> &'static str {
    match command {
        Command::New(Strip::Agent) => "new session chat agent page browser thread",
        Command::Reopen => "undo close closed history back restore",
        Command::Close => "pane page",
        Command::Settle => "archive done finish delete",
        Command::Control => "notifications waiting needs you home tasks",
        Command::Inbox => "mail letters over the box side",
        Command::Settings => "preferences options configuration setup",
        Command::Waiting => "needs you question asks answer attention jump",
        Command::Usage => "limits plan plans quota cost spend tokens billing",
        Command::List => "sidebar side bar hide show collapse narrow",
        Command::Alone => "full screen fullscreen zen focus maximize large hide sidebar",
        Command::Split(Side::Right) => "split beside side by right pane",
        Command::Split(_) => "split under pane",
        Command::LastTab => "previous switch recent",
        Command::Size(1..) => "zoom in bigger",
        Command::Size(_) => "zoom out",
        _ => "",
    }
}

fn also(setting: &str) -> &'static str {
    match setting {
        "size" => "fonts text zoom bigger larger smaller scale letters",
        "frame" => {
            "look frame dark darker black ultra light lighter night theme appearance colour color mode background"
        }
        "lines" => "compact density rows sidebar",
        "slim" => "sidebar narrow collapse",
        "number" => "badge dock notifications count unread",
        "names" => "names title rename",
        "agents-pages" => "browser headless",
        "agents-open" => "browser drawings files side pane automatically",
        "agents-use" => "browser chrome playwright web",
        "bookmarks-bar" => "bookmarks favorites favourites bar",
        "sign-ins" => "login logins password passwords account signed sign ins websites sites browser cookies",
        "brings" => "login logins password passwords sign ins cookies chrome edge",
        "visits" => "visited visits pages websites sites browser",
        "search-with" => "google duckduckgo bing engine default",
        "begins-with" => "default agent model models startup claude codex antigravity grok omp devin",
        "agents-may" => "permissions permission approve allow rights ask asking bypass auto mode",
        "resumes" => "limit plan reset continue resume wait night",
        "renews" => "update updates upgrade",
        "calls" | "calls-for-all" => "notifications notify alerts sounds mute silent quiet disturb banner",
        "help-words" => "while you write autocomplete completion suggestions",
        "help-slips" => "while you write spelling autocorrect typos correct",
        "help-next" => "while you write suggestions suggest predict prompt",
        "help-learns" => "while learned so far forget habits",
        _ => "",
    }
}

fn by_key((keys, command, name): &(&str, Command, &str)) -> CanDo {
    CanDo { does: Doable::Run(*command), name: (*name).into(), end: (*keys).into(), is_key: true }
}

impl Desk {
    /// The session one is in, or beside.
    pub fn session_here(&self) -> Option<ThingId> {
        self.talk_of(self.tab()?.at).filter(|it| self.thing(*it).is_some_and(Thing::is_thread))
    }

    /// What one does most from Find, before a word is typed: each with its keys.
    pub fn does_first(&self) -> Vec<CanDo> {
        let first = [Command::New(Strip::Agent), Command::Control, Command::Settings];
        first.iter().filter_map(|it| KEYS.iter().find(|(_, does, _)| does == it)).map(by_key).collect()
    }

    /// What all these words fit: first where they are in its name.
    pub fn can_do(&self, words: &str) -> Vec<CanDo> {
        let low = words.to_lowercase();
        let said: Vec<_> = low.split_whitespace().collect();
        let parts = telling(&low);
        if parts.is_empty() {
            return vec![];
        }
        let begins = |all: &str, part: &str| all.split([' ', ',']).any(|word| word.starts_with(part));
        let fits = |name: &str, other: &str| {
            let name = name.to_lowercase();
            // Letter for letter from its beginning, all of its words, or what else one calls it. Several words that begin what
            // else it is called are as good as its name.
            [
                name.starts_with(&low) || said.len() > 1 && other.starts_with(&low),
                parts.iter().all(|it| begins(&name, it)),
                parts.iter().all(|it| begins(&name, it) || begins(other, it)),
            ]
            .iter()
            .position(|it| *it)
        };
        // What one is in the middle of has no place here, and tabs are found by their names.
        let does = |c: &Command| !matches!(c, Command::Find | Command::Escape | Command::Tab(_) | Command::Nova);
        let key = |it: &(&str, Command, &str)| Some((fits(it.2, others(it.1))?, by_key(it)));
        let plain = |does, name: &str, other| {
            Some((fits(name, other)?, CanDo { does, name: name.into(), end: String::new(), is_key: false }))
        };
        let set = |it: Setting| {
            let name = it.whole();
            let end = it.says(&it.now).to_owned();
            Some((fits(&name, also(it.key))?, CanDo { does: Doable::Set(it.key), name, end, is_key: false }))
        };
        // A choice by its own name: of how Nova looks and with what it searches, and never of what agents may do. One word of it
        // brings the setting first, and its beginning the choice itself.
        let take = |it: &Setting| {
            let one = |(at, (_, says)): (usize, &(String, String))| {
                let its = says.to_lowercase();
                let fit = if its.starts_with(&low) {
                    0
                } else if parts.iter().any(|part| begins(&its, part)) {
                    fits(&format!("{} {its}", it.name), "").map(|_| 3)?
                } else {
                    return None;
                };
                let end = if *says == it.says(&it.now) { "Now" } else { "" };
                let name = format!("{}: {says}", it.name);
                Some((fit, CanDo { does: Doable::Take(it.key, at), name, end: end.into(), is_key: false }))
            };
            it.all.iter().enumerate().filter_map(one).collect::<Vec<_>>()
        };
        let settings = self.settings();
        let taken: Vec<_> = settings.iter().filter(|it| TAKEN.contains(&it.key)).flat_map(take).collect();
        let here = if self.session_here().is_some() { OF_A_SESSION } else { &[] };
        let mut all: Vec<_> = KEYS
            .iter()
            .filter(|it| does(&it.1))
            .filter_map(key)
            .chain(plain(Doable::CloseAll, "Close all tabs", "everything"))
            .chain({
                // "github" alone is the service.
                let fit =
                    fits("Tell us what broke", "bug issue report feedback problem help wrong crash error support");
                let can =
                    |fit| (fit, CanDo { does: Doable::Broke, name: BROKE.into(), end: String::new(), is_key: false });
                fit.map(can)
            })
            .chain(plain(Doable::Weighs, WEIGHS, "ram size large heavy slow what takes uses much"))
            .chain(plain(Doable::Updates, "Updates of Nova", "version newest check release changelog what is new"))
            .chain(plain(
                Doable::Import,
                IMPORT,
                "old continue resume history bring over move earlier previous past t3 code",
            ))
            .chain(plain(Doable::Terminal, "New terminal", "shell console command open"))
            .chain(
                PLUGS
                    .iter()
                    .filter_map(|it| plain(Doable::New(it), &format!("New {}", it.name.to_lowercase()), it.also)),
            )
            .chain(settings.into_iter().filter_map(set))
            .chain(taken)
            .chain(PLACES.iter().chain(here).filter_map(|(to, name, other)| plain(Doable::Go(*to), name, other)))
            .collect();
        all.sort_by_key(|it| it.0);
        all.into_iter().map(|it| it.1).collect()
    }

    /// The settings that these words fit, each once, with those first that Find would show first.
    pub fn settings_for(&self, words: &str) -> Vec<Setting> {
        let mut all = self.settings();
        let mut found = vec![];
        for it in self.can_do(words) {
            if let Doable::Set(key) | Doable::Take(key, _) = it.does
                && let Some(at) = all.iter().position(|it| it.key == key)
            {
                found.push(all.remove(at));
            }
        }
        found
    }

    /// What Find takes with one press.
    pub fn take_choice(&mut self, key: &str, at: usize) {
        let to = self.setting(key).filter(|_| TAKEN.contains(&key)).and_then(|it| Some(it.all.get(at)?.0.clone()));
        if let Some(to) = to {
            self.set(key, &to);
        }
    }

    /// Every tab goes, and what was in them goes on. Each comes back as a closed one does.
    pub fn close_all(&mut self) {
        let all: Vec<_> = self.tabs().iter().rev().map(|it| it.id).collect();
        all.into_iter().for_each(|id| self.close_tab(id));
    }
}
