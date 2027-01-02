//! Nova's settings, once: the page draws this list, and an agent whom the person asks for a change gets the same one.

use crate::{
    Desk, Fact, Ground, Help, Lines, SIZES, Show, SignIns, connected::here, groups::ASKED_FOR, models::models,
    search::WAYS, words,
};
use nova_model::{Browser, PageAnswer, Rights, ThingId, Tidy, tools::Set};

const LINES: [(Lines, &str, &str); 3] =
    [(Lines::One, "1", "One"), (Lines::Two, "2", "Two"), (Lines::Three, "3", "Three")];
const HELPS: [(Help, &str, &str); 3] = [
    (Help::Words, "help-words", "Complete words with Tab"),
    (Help::Slips, "help-slips", "Correct typos automatically"),
    (Help::Next, "help-next", "Suggest what to write next"),
];

/// One choice of what agents may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct May {
    pub rights: Rights,
    pub name: &'static str,
    pub about: &'static str,
}

/// On hover of the first, for it is what one would not expect there.
pub const STILL: &str = "Anything you allowed in an agent\u{2019}s own settings still runs without asking.";

/// The last one is offered no more. Who has it sees it until they choose another.
const RIGHTS: [May; 4] = [
    May { rights: Rights::Asks, name: "Ask before commands", about: "You approve each command" },
    May { rights: Rights::Auto, name: "Auto", about: "Agents decide what to ask" },
    May { rights: Rights::All, name: "Bypass", about: "Nova never asks" },
    May { rights: Rights::Reads, name: "Read-only", about: "Agents can't change anything" },
];

pub fn may(rights: Rights) -> &'static May {
    RIGHTS.iter().find(|it| it.rights == rights).unwrap_or(&RIGHTS[0])
}

/// What one can choose, where this holds now.
pub fn ways(now: Option<Rights>) -> impl Iterator<Item = &'static May> {
    RIGHTS.iter().filter(move |it| it.rights != Rights::Reads || now == Some(Rights::Reads))
}

pub const SEARCH: &str = "search-with";
pub const GLASS: &str = "glass";
/// The two that have a name, and how much tint each has, in percent. The first is so where nobody chose.
const GLASSES: [(&str, &str, u16); 2] = [("clear", "Clear", 5), ("tinted", "Tinted", 70)];

/// `40`, `40%` or `40% tinted`, as an agent, a hand or another computer says it.
pub(crate) fn tint(says: &str) -> Option<u16> {
    let number = says.strip_suffix(" tinted").unwrap_or(says);
    number.strip_suffix('%').unwrap_or(number).parse().ok().filter(|it| *it <= 100)
}

pub const CALLS: &str = "calls";
const CALLS_ALL: &str = "calls-for-all";
pub const BEGINS: &str = "begins-with";
const PAGES: &str = "agents-pages";
const OPENS: &str = "agents-open";
pub const MAY: &str = "agents-may";
pub const AGENTS_MAY: &str = "Agent permissions";
/// Where Nova goes by itself, in few words, and then each of them.
pub const TELLS_NOBODY: &str = "No telemetry. Nova goes online for updates, prices and your own computers.";
pub const ASKS_WHOM: &str = "GitHub for Nova updates and prices. Each agent's maker, npm and PyPI for agent updates. With a phone or another computer, a relay that can't read your data.";
const VISITS: &str = "visits";
#[cfg(target_os = "macos")]
const BRINGS: &str = "brings";
pub const SIGN_INS: &str = "sign-ins";
const USES: [(SignIns, &str, &str); 3] = [
    (SignIns::Everywhere, "everywhere", "Everywhere"),
    (SignIns::Ask, "ask", "Ask"),
    (SignIns::Never, "never", "Never"),
];
/// Which browser agents use.
const BROWSER: &str = "agents-use";
const BROWSERS: [(&str, &str, Browser); 3] =
    [("nova", "Nova's browser", Browser::Nova), ("ask", "Ask me", Browser::Ask), ("any", "Any browser", Browser::Any)];
/// After how many hours what nobody used goes.
const TABS: &str = "tidy-tabs";
const SESSIONS: &str = "tidy-sessions";
const AFTER: [(u32, &str); 8] = [
    (0, "Never"),
    (6, "6 hours"),
    (12, "12 hours"),
    (24, "1 day"),
    (72, "3 days"),
    (168, "1 week"),
    (336, "2 weeks"),
    (720, "1 month"),
];
/// These to choose from, and the one that holds now though it is none of them.
fn after(hours: &[u32], now: u32) -> Vec<(String, String)> {
    let all = AFTER.iter().filter(|it| hours.contains(&it.0) || it.0 == now);
    all.map(|it| (it.0.to_string(), it.1.to_owned())).collect()
}
/// In the words of the setting.
pub(crate) fn tidy_name(hours: u32) -> String {
    let known = AFTER.iter().find(|it| it.0 == hours);
    known.map_or_else(|| crate::words::many(hours as usize, "hour", "hours"), |it| it.1.into())
}
const MARKS: &str = "bookmarks-bar";
pub const LEARNS: &str = "help-learns";
const NAMES: &str = "names";
const WRITES: &str = "Typing help";
const UNDER_BOX: &str = "Below the message box";
const AT_FOOT: &str = "Status bar";
const ON: &str = "on";
const OFF: &str = "off";

/// How one chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Switch,
    /// A few side by side.
    Several,
    Menu,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub key: &'static str,
    /// Over which it stands on the page.
    pub head: &'static str,
    pub name: &'static str,
    pub about: String,
    pub way: Way,
    /// What there is to choose from: a short name for the code, and the words for the person. Either of them sets it.
    pub all: Vec<(String, String)>,
    pub now: String,
}

/// What one changes often is on top, then what belongs together, and what gives something away is last. What is not named
/// here comes behind these as it is.
const ORDER: [&str; 27] = [
    "frame",
    GLASS,
    "size",
    "lines",
    "slim",
    MAY,
    BEGINS,
    "resumes",
    "renews",
    NAMES,
    TABS,
    SESSIONS,
    "help-words",
    "help-slips",
    "help-next",
    LEARNS,
    SEARCH,
    MARKS,
    BROWSER,
    SIGN_INS,
    PAGES,
    OPENS,
    VISITS,
    "brings",
    CALLS,
    CALLS_ALL,
    "number",
];

/// The page of the settings on which it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    Look,
    /// At the end of the page for agents, once for all of them.
    Agents,
    Sessions,
    Browser,
    Notifications,
}

impl Setting {
    pub fn sheet(&self) -> Sheet {
        match self.head {
            _ if self.key == "number" => Sheet::Notifications,
            "Agents" | AGENTS_MAY => Sheet::Agents,
            WRITES => Sheet::Sessions,
            _ if matches!(self.key, NAMES | TABS | SESSIONS) => Sheet::Sessions,
            "Browser" => Sheet::Browser,
            "Notifications" => Sheet::Notifications,
            _ => Sheet::Look,
        }
    }

    /// The how manyth on its page.
    pub fn place(&self) -> usize {
        ORDER.iter().position(|it| *it == self.key).unwrap_or(ORDER.len())
    }

    /// One sets it once, or never. It lies behind a line of its page.
    pub fn is_rare(&self) -> bool {
        matches!(self.key, NAMES | TABS | SESSIONS | VISITS | PAGES | OPENS | "brings")
            || self.head == WRITES
            || matches!(self.head, UNDER_BOX | AT_FOOT)
    }

    /// What was chosen before anybody chose. Only of what is rare.
    fn begins(&self) -> &'static str {
        match self.key {
            TABS => "12",
            SESSIONS => "0",
            VISITS | PAGES | "brings" => OFF,
            key if ASKED_FOR.iter().any(|fact| Fact::FOOT.iter().any(|it| it.0 == *fact && it.1 == key)) => OFF,
            _ => ON,
        }
    }

    /// The person chose it otherwise and wants to find it again.
    pub fn is_changed(&self) -> bool {
        self.is_rare() && self.now != self.begins()
    }

    /// In a few words, for the line behind which it lies.
    pub fn part(&self) -> &'static str {
        match self.key {
            NAMES => "names",
            TABS | SESSIONS => "old tabs and sessions",
            VISITS => "browsing history",
            PAGES => "where agents work",
            OPENS => "what agents open",
            "brings" => "sign-ins from other browsers",
            _ if self.head == UNDER_BOX => "message box",
            _ if self.head == AT_FOOT => "status bar",
            _ => "typing help",
        }
    }

    pub fn is_on(&self) -> bool {
        self.now == ON
    }

    /// What it is, where its page is not around it.
    pub fn whole(&self) -> String {
        if [UNDER_BOX, AT_FOOT].contains(&self.head) {
            format!("{}: {}", self.head, self.name)
        } else {
            self.name.into()
        }
    }

    /// All that it can be, for an agent.
    fn can_be(&self) -> String {
        let all = self.all.iter().map(|it| it.1.as_str()).collect::<Vec<_>>().join(", ");
        if self.key == GLASS { all + ", or 0% to 100% tinted" } else { all }
    }

    /// The words of a choice.
    pub fn says<'a>(&'a self, to: &'a str) -> &'a str {
        self.all.iter().find(|it| it.0 == to).map_or(to, |it| &it.1)
    }
}

impl Desk {
    pub fn ground(&self) -> Ground {
        self.taste.ground.with(self.taste.black_frame)
    }

    /// How much tint the glass has, from 0 to 100.
    pub fn glass(&self) -> u16 {
        self.taste.glass.map_or(GLASSES[0].2, |it| it.min(100))
    }

    /// The bookmarks stand under the address of a page.
    pub fn has_marks_bar(&self) -> bool {
        self.taste.marks_bar
    }

    /// Agents may look up where the person was on the web.
    pub fn shows_visits(&self) -> bool {
        self.taste.shows_visits
    }

    /// The sign-ins of another browser come along, on a Mac.
    pub fn brings_sign_ins(&self) -> bool {
        self.taste.brings_sign_ins
    }

    /// Whether agents work with the sign-ins of the person. A site that they answered for keeps its own.
    pub fn sign_ins(&self) -> SignIns {
        self.taste.sign_ins
    }

    pub fn signed(&self) -> &std::collections::BTreeMap<String, bool> {
        &self.taste.signed
    }

    /// What the person says of one site, in every window. Nothing: it is as all others.
    pub fn say_signed(&mut self, site: &str, open: Option<bool>) {
        match open {
            Some(open) => _ = self.taste.signed.insert(site.into(), open),
            None => _ = self.taste.signed.remove(site),
        }
    }

    /// The parts of "General" stand under it in the settings.
    pub fn general_is_open(&self) -> bool {
        self.taste.general
    }

    pub fn opens_general(&mut self, open: bool) {
        if self.taste.general != open {
            self.taste.general = open;
            self.stale = true;
            self.show(Show::Control);
        }
    }

    pub fn settings(&self) -> Vec<Setting> {
        let one = |key, head, name, about: &str, way, all: Vec<(String, String)>, now: String| Setting {
            key,
            head,
            name,
            about: about.into(),
            way,
            all,
            now,
        };
        let switch = |key, head, name, about: &str, is: bool| {
            let all = [ON, OFF].map(|it| (it.to_owned(), it.to_owned())).into();
            one(key, head, name, about, Way::Switch, all, if is { ON } else { OFF }.into())
        };
        let same = |it: &str| (it.to_owned(), it.to_owned());
        let sizes = SIZES.map(|it| same(&it.to_string())).into();
        let lines = LINES.map(|(_, n, name)| (n.to_owned(), name.to_owned())).into();
        let now = LINES.iter().find(|it| it.0 == self.lines()).map_or("", |it| it.1);
        let way = self.searches().1;
        let mut all = vec![
            one("size", "Appearance", "Interface size (%)", "", Way::Several, sizes, self.size().to_string()),
            one(
                "frame",
                "Appearance",
                "Theme",
                "",
                Way::Several,
                Ground::ALL.map(|it| (it.key().to_owned(), it.name().to_owned())).into(),
                self.ground().key().into(),
            ),
            one(
                GLASS,
                "Appearance",
                "Glass",
                "",
                Way::Several,
                GLASSES.map(|it| (it.0.to_owned(), it.1.to_owned())).into(),
                GLASSES
                    .iter()
                    .find(|it| it.2 == self.glass())
                    .map_or_else(|| format!("{}% tinted", self.glass()), |it| it.0.into()),
            ),
            one("lines", "Appearance", "Lines per session", "", Way::Several, lines, now.into()),
            switch("slim", "Appearance", "Compact sidebar", "", self.slim()),
            switch("number", "Appearance", "Badge on the app icon", "", self.counts_at_icon()),
            switch(MARKS, "Browser", "Show bookmarks bar", "", self.has_marks_bar()),
            switch(
                VISITS,
                "Browser",
                "Let agents search your browsing history",
                "Page titles and addresses only",
                self.shows_visits(),
            ),
            one(
                PAGES,
                "Browser",
                "Show pages that agents use",
                "",
                Way::Several,
                [(OFF, "In the background"), (ON, "To the side")]
                    .map(|(to, says)| (to.to_owned(), says.to_owned()))
                    .into(),
                if self.taste.pages_beside { ON } else { OFF }.into(),
            ),
            one(
                OPENS,
                "Browser",
                "Show files that agents open",
                "",
                Way::Several,
                [(ON, "To the side"), (OFF, "As a link")].map(|(to, says)| (to.to_owned(), says.to_owned())).into(),
                if self.taste.no_opens { OFF } else { ON }.into(),
            ),
            one(
                SIGN_INS,
                "Browser",
                "Sign-ins for agents",
                "",
                Way::Several,
                USES.map(|(_, to, says)| (to.to_owned(), says.to_owned())).into(),
                USES.iter().find(|it| it.0 == self.sign_ins()).map_or("", |it| it.1).into(),
            ),
            one(
                SEARCH,
                "Browser",
                "Search engine",
                "",
                Way::Menu,
                WAYS.map(|it| same(it.0)).into(),
                WAYS.iter().find(|it| it.1 == way).map_or(way, |it| it.0).into(),
            ),
        ];
        #[cfg(target_os = "macos")]
        all.push(switch(
            BRINGS,
            "Browser",
            "Import sign-ins from other browsers",
            "Experimental",
            self.brings_sign_ins(),
        ));
        // It is kept by Nova on each computer, so there is no such switch before one of them has said a word.
        if self.own_novas().next().is_some() {
            all.insert(
                4,
                switch(
                    "names",
                    "Appearance",
                    "Name sessions automatically",
                    "Uses a little of your plan",
                    self.names_sessions(),
                ),
            );
            let old = self.cannot_tidy();
            let about = match old.len() {
                0 => String::new(),
                1 => format!("Update Nova on {} first", old[0]),
                _ => format!("Update Nova on {} first", old.join(" and ")),
            };
            let (tabs, sessions) = (self.closes_tabs_after(), self.settles_after());
            let (from, now) = (after(&Tidy::TABS, tabs), tabs.to_string());
            let sooner =
                if about.is_empty() && tabs > 0 { "Close pages when agents are done with them" } else { &about };
            all.insert(5, one(TABS, "Appearance", "Close tabs not used for", sooner, Way::Menu, from, now));
            let (from, now) = (after(&Tidy::SESSIONS, sessions), sessions.to_string());
            all.insert(6, one(SESSIONS, "Appearance", "Settle sessions not used for", &about, Way::Menu, from, now));
        }
        if let Some(at) = here(self) {
            let can = self
                .agents_at(at)
                .unwrap_or_default()
                .iter()
                .filter(|it| it.version.is_some() && it.signed_in != Some(false));
            if let Some(now) = self.begins_now(at) {
                all.push(one(
                    BEGINS,
                    "Agents",
                    "Agent for new sessions",
                    "",
                    Way::Menu,
                    can.map(|it| same(&it.label)).collect(),
                    now,
                ));
            }
        }
        if self.own_novas().next().is_some() {
            let at = all.iter().position(|it| it.key == PAGES).unwrap_or(all.len());
            let now = BROWSERS.iter().find(|it| it.2 == self.browser()).map_or("", |it| it.0);
            let ways = BROWSERS.map(|it| (it.0.to_owned(), it.1.to_owned())).into();
            all.insert(at, one(BROWSER, "Browser", "Browser for agents", "", Way::Several, ways, now.into()));
            all.push(switch("resumes", "Agents", "Resume automatically when a plan limit resets", "", self.resumes()));
            all.push(switch("renews", "Agents", "Update agents automatically", "", self.renews()));
        }
        all.push(switch(CALLS, "Notifications", "Notify me in other apps when something needs me", "", self.calls()));
        let about = "";
        all.push(switch(CALLS_ALL, "Notifications", "Also when something is finished", about, self.calls_for_all()));
        let whose: Vec<_> = self.say_next().into_iter().map(Into::into).collect();
        let costs = if whose.is_empty() { String::new() } else { words::costs(whose) };
        let mut writes = |key, name, about: &str, is| all.push(switch(key, WRITES, name, about, is));
        HELPS.iter().for_each(|it| writes(it.1, it.2, if it.0 == Help::Next { &costs } else { "" }, self.helps(it.0)));
        writes(LEARNS, "Learn from what you write", "Only on this computer", self.learns());
        for (head, facts) in [(UNDER_BOX, Fact::UNDER.as_slice()), (AT_FOOT, Fact::FOOT.as_slice())] {
            all.extend(facts.iter().map(|(fact, key, name)| switch(key, head, name, "", self.says(*fact))));
        }
        // First of all, for it says what agents do with everything else.
        if let Some(may) = here(self).and_then(|at| self.rights_at(at)) {
            let ways = ways(Some(may)).map(|it| (it.name.to_lowercase(), it.name.to_owned())).collect();
            let now = self::may(may).name.to_lowercase();
            all.insert(0, one(MAY, AGENTS_MAY, AGENTS_MAY, "", Way::Menu, ways, now));
        }
        all
    }

    pub fn setting(&self, key: &str) -> Option<Setting> {
        self.settings().into_iter().find(|it| it.key == key)
    }

    /// The person sets it, with a press or with their yes. False: there is no such choice.
    pub fn set(&mut self, key: &str, to: &str) -> bool {
        let Some(it) = self.setting(key) else { return false };
        let to = to.trim();
        // What is kept goes first: one look is kept under the word that another one is called by.
        let same = |(short, says): &&(String, String)| short.eq_ignore_ascii_case(to) || says.eq_ignore_ascii_case(to);
        let choice = it.all.iter().find(|it| it.0 == to).or_else(|| it.all.iter().find(same)).map(|it| it.0.clone());
        let (at, known) = (here(self), choice.is_some());
        let to = choice.unwrap_or_else(|| to.to_owned());
        if known && to == it.now {
            return true;
        }
        match key {
            SEARCH => return self.search_with(WAYS.iter().find(|it| it.0 == to).map_or(&*to, |it| it.1)),
            BEGINS => return at.is_some_and(|at| self.begin_as(at, &to)),
            GLASS => {
                let named = GLASSES.iter().find(|it| it.0 == to).map(|it| it.2);
                let Some(tint) = named.or_else(|| tint(&to)) else { return false };
                self.taste.glass = (tint != GLASSES[0].2).then_some(tint);
                self.stale = true;
                self.show(crate::Show::Control);
            }
            _ if !known => return false,
            "size" => to.parse().into_iter().for_each(|to| self.show_size(to)),
            "lines" => LINES.iter().filter(|it| it.1 == to).for_each(|it| self.show_lines(it.0)),
            "frame" => {
                self.taste.ground = Ground::ALL.into_iter().find(|it| it.key() == to).unwrap_or_default();
                self.taste.black_frame = self.taste.ground.is_black();
                self.stale = true;
                self.show(crate::Show::Control);
            }
            PAGES => self.taste.pages_beside = to == ON,
            OPENS => self.taste.no_opens = to != ON,
            MARKS => {
                self.taste.marks_bar = to == ON;
                self.stale = true;
                self.show(crate::Show::Tabs);
            }
            VISITS => self.taste.shows_visits = to == ON,
            #[cfg(target_os = "macos")]
            BRINGS => self.taste.brings_sign_ins = to == ON,
            SIGN_INS => USES.iter().filter(|it| it.1 == to).for_each(|it| self.taste.sign_ins = it.0),
            "slim" => self.make_slim(!self.slim()),
            "number" => self.number_or_not(),
            "names" => self.name_or_not(),
            TABS => to.parse().into_iter().for_each(|hours| self.close_tabs_after(hours)),
            SESSIONS => to.parse().into_iter().for_each(|hours| self.settle_after(hours)),
            "renews" => self.renew_or_not(),
            "resumes" => self.resume_or_not(),
            BROWSER => BROWSERS.iter().filter(|it| it.0 == to).for_each(|it| self.browse_with(it.2)),
            CALLS => self.call_or_not(),
            CALLS_ALL => self.call_for_all_or_not(),
            MAY => {
                if let Some(may) = ways(self.rights_everywhere()).find(|it| it.name.eq_ignore_ascii_case(&to)) {
                    self.let_all(may.rights);
                }
            }
            LEARNS => self.learn_or_not(),
            _ => {
                HELPS.iter().filter(|it| it.1 == key).for_each(|it| self.help_or_not(it.0));
                Fact::UNDER.iter().chain(&Fact::FOOT).filter(|it| it.1 == key).for_each(|it| self.say_or_not(it.0));
            }
        }
        true
    }

    /// An agent sets it because the person asked for that. What an agent may do and where words are sent it only proposes.
    pub(crate) fn sets(&mut self, key: Option<&str>, to: Option<&str>) -> Result<PageAnswer, String> {
        let all = self.settings();
        let says = |text| PageAnswer { ok: true, text, ..PageAnswer::default() };
        let Some(key) = key else {
            let line = |it: &Setting| format!("{}: {} = {} ({})", it.key, it.whole(), it.says(&it.now), it.can_be());
            return Ok(says(all.iter().map(line).collect::<Vec<_>>().join("\n")));
        };
        let Some(it) = all.iter().find(|it| it.key.eq_ignore_ascii_case(key) || it.name.eq_ignore_ascii_case(key))
        else {
            return Err("There is no such setting. Without what you get all of them.".into());
        };
        let Some(to) = to.map(str::trim).filter(|it| !it.is_empty()) else {
            return Ok(says(format!("{} is {}.", it.whole(), it.says(&it.now))));
        };
        // It says the name that a person says.
        let known = it.all.iter().find(|one| one.1.eq_ignore_ascii_case(to));
        let known = known.or_else(|| it.all.iter().find(|one| one.0.eq_ignore_ascii_case(to)));
        let set = |now: String, asks| {
            Some(Set { key: it.key.into(), was: it.now.clone(), asks, name: it.says(&now).to_owned(), now })
        };
        if known.is_some_and(|one| one.0 == it.now) {
            return Ok(says(format!("{} is {} already.", it.whole(), it.says(&it.now))));
        }
        if matches!(it.key, MAY | VISITS | SIGN_INS | BROWSER | "renews" | "resumes" | "brings")
            || it.key == SEARCH && known.is_none()
        {
            let fits = known.is_some()
                || it.key == SEARCH && to.contains("%s") && words::address(&to.replace("%s", "")).is_some();
            if !fits {
                return Err(format!("It can be: {}.", it.can_be()));
            }
            let text = "Nothing changed yet. Only the person decides this: a button for it stands in your talk now. Say so in one sentence.";
            return Ok(PageAnswer { set: set(known.map_or(to, |it| &it.0).into(), true), ..says(text.into()) });
        }
        if !self.set(it.key, known.map_or(to, |it| &it.0)) {
            return Err(format!("It can be: {}.", it.can_be()));
        }
        let now = self.setting(it.key).map_or(String::new(), |it| it.now);
        let text = format!(
            "{} is {} now, it was {}. The person sees it in your talk and can take it back there.",
            it.whole(),
            it.says(&now),
            it.says(&it.now)
        );
        Ok(PageAnswer { set: set(now, false), ..says(text) })
    }

    /// Who answers first, as an agent says it: the program alone, or the model that was chosen.
    fn begins_now(&self, at: usize) -> Option<String> {
        let agent = self.begins_with(at)?;
        let agents = self.agents_at(at)?;
        let it = agents.iter().find(|it| it.name == agent)?;
        let pick = self.last_pick(at).filter(|p| **p != crate::models::first_of(it));
        let named = pick
            .and_then(|p| Some((p, nova_model::ModelInfo::listed(&it.models, it.can.own_first, p.model.as_ref()?)?)));
        Some(named.map_or_else(
            || it.label.clone(),
            |(p, m)| format!("{} {}", m.label, p.effort.as_deref().unwrap_or("")).trim().to_owned(),
        ))
    }

    /// The label of a program, or a model of any with its effort.
    fn begin_as(&mut self, at: usize, to: &str) -> bool {
        let agents = self.agents_at(at).unwrap_or_default();
        if let Some(agent) = agents.iter().find(|it| it.label == to || it.name == to).map(|it| it.name.clone()) {
            self.begin_with(at, &agent);
            return true;
        }
        let now = self.last_pick(at).cloned();
        let listed = now.as_ref().map(|it| self.as_listed(at, it));
        let Ok(pick) = crate::here::meant(now, listed, &models(agents), to) else { return false };
        self.remember_startup(at, &pick);
        [crate::Show::Control, crate::Show::Tabs].into_iter().for_each(|it| self.show(it));
        self.stale = true;
        true
    }
}
