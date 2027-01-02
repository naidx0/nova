//! What the person set, and what they are known by here: the same in each of their windows. Tabs, folds and widths belong to
//! one window (`places.rs`).

use std::collections::{BTreeMap, BTreeSet};

use nova_model::{HostId, Ms, Pick, ThingId, WorkspaceId, health::By};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::groups::Lines;
use crate::hints::Help;
use crate::leans::Leans;
use crate::models::{STARS, Star};
use crate::places::Fact;
use crate::{Desk, Out};

pub const PIECE: &str = "taste";
/// The computers that got passwords from here. Only the window reads it.
pub const GAVE: &str = "gave-passwords";
/// The marks of the passwords of which no other computer says any more that they are new here. Only the window reads it.
pub const MARKS: &str = "settled-passwords";
/// The sites where passwords are kept, whichever window kept them. Only the window reads it.
pub const DOORS: &str = "kept-doors";
/// The pieces that are the same in every window of the person, by their names.
pub const SHARED: [&str; 8] =
    [PIECE, STARS, crate::chart::INDEX, crate::habits::PIECE, GAVE, MARKS, DOORS, crate::carry::SETTLED];

/// What agents do where the person is signed in and said nothing of that site.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignIns {
    /// They work there as the person.
    Everywhere,
    /// They stay out and do not ask.
    Never,
    /// Also for what a later Nova wrote: it opens nothing.
    #[default]
    #[serde(other)]
    Ask,
}

/// How light the window is, from the lightest to the darkest. `looks.css` in the window has the colours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ground {
    Dusk,
    /// Night with a frame that is almost black: "Black" for the person. What is kept has the names of 0.0.7.
    Ultra,
    /// All of it is almost black: "Ultra black".
    Black,
    /// Also for what a later Nova wrote.
    #[default]
    #[serde(other)]
    Night,
}

impl Ground {
    pub const ALL: [Self; 4] = [Self::Dusk, Self::Night, Self::Ultra, Self::Black];

    /// For the code, and as it is kept.
    pub fn key(self) -> &'static str {
        match self {
            Self::Dusk => "dusk",
            Self::Night => "night",
            Self::Ultra => "ultra",
            Self::Black => "black",
        }
    }

    /// While there were two of them it was kept whether the frame is black. It still is, for who goes back to that Nova, and
    /// what they choose there holds here.
    pub fn with(self, black_frame: bool) -> Self {
        match self {
            _ if black_frame == self.is_black() => self,
            _ if black_frame => Self::Ultra,
            _ => Self::Night,
        }
    }

    pub fn is_black(self) -> bool {
        matches!(self, Self::Ultra | Self::Black)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Dusk => "Dusk",
            Self::Night => "Night",
            Self::Ultra => "Black",
            Self::Black => "Ultra black",
        }
    }
}

/// Up to the first of these files all of it lay among the places, under the same names.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Taste {
    /// Presence is the original list of names. A time without a name records its removal.
    pub groups: BTreeSet<String>,
    group_times: BTreeMap<String, Ms>,
    /// In which order the pages stood in the groups of tabs that were closed here.
    pub bundled: BTreeMap<String, Vec<ThingId>>,
    pub lines: Lines,
    /// What the line at the bottom does not show.
    pub quiet: BTreeSet<Fact>,
    /// What it shows only when it was asked for.
    pub also: BTreeSet<Fact>,
    pub no_disk: bool,
    /// Which kinds of folders lay on the disk of a computer last time.
    pub folders: BTreeMap<HostId, Vec<By>>,
    /// The line at the bottom from left to right, by the names of what it shows. Empty: as it comes.
    pub foot: Vec<String>,
    /// How the box does not help.
    pub no_help: BTreeSet<Help>,
    /// Beside those, for an older Nova knows no more kinds of them.
    pub no_learning: bool,
    /// The guesses of an agent's program, and the words behind the caret.
    pub guess_rests: crate::hints::Rests,
    pub word_rests: crate::hints::Rests,
    /// Nova's sign in the dock or the task bar has no number.
    pub no_number: bool,
    /// When the person last had the Inbox in front of them.
    pub looked: Ms,
    /// Services that the person does not want offered in this project.
    pub not_now: BTreeSet<(Option<WorkspaceId>, String)>,
    /// Whether updates of agents shall come by themselves was asked, and is not asked again.
    pub asked_updates: bool,
    /// What is not set up and the person does not want now.
    pub put_off: crate::steps::Kept,
    /// GitHub was there when it was asked last.
    pub github: bool,
    /// The person said that an admin has to let Nova into their Slack first.
    pub slack_waits: bool,
    /// The local default kept by older windows.
    pub pick: Option<Pick>,
    /// A program may offer different models on each computer, even with the same name.
    pub picks: BTreeMap<HostId, Pick>,
    /// Where it was chosen in Settings. While its model is not there, the default of its agent stands in for it.
    pub from_settings: BTreeSet<HostId>,
    /// Who got the last messages of the person on each computer, and when.
    pub lately: BTreeMap<HostId, Vec<(Ms, Pick)>>,
    /// What was taken last behind `@` and `/`, as it stood in the box.
    pub named: Vec<String>,
    /// With what the web is searched. Nothing is the first way there is.
    pub search: Option<String>,
    /// The system says nothing when something needs the person who is in another program.
    pub silent: bool,
    /// Also what waits in the Inbox and what is done brings a card or a message, and not only what an agent asks.
    pub every: bool,
    /// What the person made of words that could be for the web or for an agent.
    pub leans: Leans,
    /// How large everything is, in percent. Nothing is as it comes.
    pub size: Option<u16>,
    /// Pages of agents stand beside from the beginning.
    pub pages_beside: bool,
    /// What agents open without being asked is only a row in the talk.
    pub no_opens: bool,
    /// The parts of "General" stand under it in the settings.
    pub general: bool,
    /// Agents may look up where the person was on the web.
    pub shows_visits: bool,
    /// Nova offers to bring the sign-ins of another browser of this Mac too.
    pub brings_sign_ins: bool,
    /// Whether agents work with the sign-ins of the person.
    pub sign_ins: SignIns,
    /// The sites for which the person said it otherwise: open to agents, or closed.
    pub signed: BTreeMap<String, bool>,
    /// The bookmarks stand under the address of a page.
    pub marks_bar: bool,
    /// `ground` in the words of an older Nova.
    pub black_frame: bool,
    pub ground: Ground,
    /// How much tint the glass has, in percent. Nothing is "Clear", whatever that is in a later Nova.
    pub glass: Option<u16>,
    /// How the person looks at the Inbox.
    pub table: crate::table::Table,
    /// When somebody last had Nova's talk in front of them.
    pub nova_seen: Ms,
    /// The person was told once that Nova tidies up by itself, or has chosen when.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub knows_tidy: bool,
    /// What was chosen last about that. An engine from before the update may still run and refuse it, and the next one gets it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tidy: Option<nova_model::Tidy>,
    /// In which order the person put the heads of the list last. Here for the same reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heads: Option<nova_model::Sorted>,
}

/// What was read of it, and what the window shows of it.
#[derive(Default)]
pub(crate) struct Was {
    /// As it is on the disk.
    kept: Vec<u8>,
    shown: Taste,
    /// What this window changed of it since the others were told, by its names.
    news: Map<String, Value>,
    /// It still lies among the places alone.
    moves: bool,
    /// Favourites that were put or taken here since the others were told.
    pub stars: Vec<(Star, bool)>,
}

impl Was {
    fn on_disk(&self) -> Taste {
        serde_json::from_slice(&self.kept).unwrap_or_default()
    }
}

impl Taste {
    pub fn set_group(&mut self, name: &str, present: bool, now: Ms) {
        let when = self.group_times.get(name).map_or(now, |at| now.max(at.saturating_add(1)));
        self.group_times.insert(name.into(), when);
        if present {
            self.groups.insert(name.into());
        } else {
            self.groups.remove(name);
        }
    }

    fn parts(&self) -> Map<String, Value> {
        if let Ok(Value::Object(all)) = serde_json::to_value(self) { all } else { Map::new() }
    }

    /// The same with what another window changed of it.
    fn with(&self, news: &Map<String, Value>) -> Option<Self> {
        let mut all = self.parts();
        all.extend(news.clone());
        let mut it: Self = serde_json::from_value(Value::Object(all)).ok()?;
        // Older windows only send live names, at time zero. An omission is not a removal.
        if news.contains_key("groups") {
            if !news.contains_key("group_times") {
                it.group_times.clear();
            }
            for name in self.group_times.keys().chain(&self.groups) {
                let was = (self.group_times.get(name).copied().unwrap_or(0), self.groups.contains(name));
                let got = (it.group_times.get(name).copied().unwrap_or(0), it.groups.contains(name));
                if was > got {
                    if let Some(&at) = self.group_times.get(name) {
                        it.group_times.insert(name.clone(), at);
                    }
                    if was.1 {
                        it.groups.insert(name.clone());
                    } else {
                        it.groups.remove(name);
                    }
                }
            }
        }
        let heads = [&self.heads, &it.heads].map(|it| it.as_ref().and_then(nova_model::Sorted::rank));
        if heads[0] >= heads[1] {
            it.heads.clone_from(&self.heads);
        }
        // Both windows say these by themselves, and the later one is so.
        (it.looked, it.nova_seen) = (it.looked.max(self.looked), it.nova_seen.max(self.nova_seen));
        Some(it)
    }
}

impl Desk {
    /// Its own file, or the places from before there was one.
    pub(crate) fn read_taste(&mut self, own: Option<Vec<u8>>, places: Option<&[u8]>) -> bool {
        self.taste_was.moves = own.is_none() && places.is_some();
        let Some(bytes) = own.as_deref().or(places) else { return true };
        let Ok(taste) = serde_json::from_slice(bytes) else { return own.is_none() };
        self.taste = taste;
        self.taste_was.kept = own.unwrap_or_default();
        true
    }

    /// What the other windows have to hear of one of `SHARED` that this one just wrote. Of the taste only what changed here:
    /// they may have changed something else in the same moment.
    pub fn shares(&mut self, name: &str, bytes: &[u8]) -> Option<Vec<u8>> {
        if name == STARS {
            let news = std::mem::take(&mut self.taste_was.stars);
            return (!news.is_empty()).then(|| serde_json::to_vec(&news).unwrap_or_default());
        }
        if name == crate::habits::PIECE {
            let news = std::mem::take(&mut self.lessons);
            return (!news.is_empty()).then(|| serde_json::to_vec(&news).unwrap_or_default());
        }
        if name != PIECE {
            return Some(bytes.to_vec());
        }
        let news = std::mem::take(&mut self.taste_was.news);
        (!news.is_empty()).then(|| serde_json::to_vec(&news).unwrap_or_default())
    }

    /// One of `SHARED` is another in another window of the person. Gives what is on the disk with it.
    pub fn hear_shared(&mut self, name: &str, bytes: &[u8]) -> Vec<u8> {
        if name == STARS {
            for (star, is) in serde_json::from_slice::<Vec<(Star, bool)>>(bytes).unwrap_or_default() {
                self.stars.retain(|it| is || *it != star);
                if is && !self.stars.contains(&star) {
                    self.stars.push(star);
                }
            }
            return serde_json::to_vec(&self.stars).unwrap_or_default();
        } else if name == crate::habits::PIECE {
            let all: Vec<crate::habits::Lesson> = serde_json::from_slice(bytes).unwrap_or_default();
            let habits = self.habits_mut();
            all.iter().for_each(|it| habits.takes(it));
            return serde_json::to_vec(habits).unwrap_or_default();
        } else if name == PIECE {
            self.hear_taste(bytes);
            return self.taste_was.kept.clone();
        } else if name == crate::carry::SETTLED {
            return self.settled_too(bytes);
        }
        bytes.to_vec()
    }

    fn hear_taste(&mut self, bytes: &[u8]) {
        let Ok(news) = serde_json::from_slice::<Map<_, _>>(bytes) else { return };
        // What was set here and not written yet stays set, and is still news for the others.
        let (Some(kept), Some(taste)) = (self.taste_was.on_disk().with(&news), self.taste.with(&news)) else { return };
        self.taste_was.kept = serde_json::to_vec(&kept).unwrap_or_default();
        self.stale |= taste != self.taste;
        let was = std::mem::replace(&mut self.taste, taste).table;
        self.table_is(&was);
    }

    /// Whether anything of it is another since the last time.
    pub(crate) fn keep_taste(&mut self) -> bool {
        let first = self.taste_was.kept.is_empty();
        let changed = self.taste_was.shown != self.taste;
        if first || changed {
            let bytes = serde_json::to_vec(&self.taste).unwrap_or_default();
            if bytes != self.taste_was.kept {
                let was = self.taste_was.on_disk().parts();
                let parts = self.taste.parts();
                let names = parts["groups"] != was["groups"] || parts["group_times"] != was["group_times"];
                let news = parts.into_iter().filter(|(name, is)| {
                    was.get(name) != Some(is) || names && matches!(name.as_str(), "groups" | "group_times")
                });
                self.taste_was.news.extend(news);
                // The places are written without it next, so it has to be there before.
                let now = std::mem::take(&mut self.taste_was.moves);
                self.outs.push(Out::Keep { name: PIECE.into(), bytes: Some(bytes.clone()), now });
                self.taste_was.kept = bytes;
            }
            self.taste_was.shown = self.taste.clone();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::{Value, json};

    use super::*;
    use crate::{Show, Strip};

    /// What a window from before wrote among its places, in its words.
    fn old() -> Value {
        json!({
            "groups": ["Release"], "bundled": {}, "lines": "three", "quiet": ["branch"], "also": ["network"], "no_disk": true,
            "foot": ["memory", "processor"], "no_help": ["slips"], "no_number": true, "looked": 7, "not_now": [], "github": true,
            "pick": null, "picks": {}, "named": ["@pay.ts"], "search": "https://find.example/?q=%s", "silent": true,
            "size": 120, "pages_beside": true, "shows_visits": true, "brings_sign_ins": true, "sign_ins": "never", "signed": {"shop.example": true}, "marks_bar": true, "black_frame": true, "nova_seen": 9,
            "table": crate::table::Table { together: crate::table::Together::State, reads: Some(400), ..Default::default() },
        })
    }

    fn kept(desk: &mut Desk) -> Vec<(String, Vec<u8>, bool)> {
        let all = desk.take().into_iter();
        all.filter_map(|it| if let Out::Keep { name, bytes, now } = it { Some((name, bytes?, now)) } else { None })
            .collect()
    }

    fn open(all: impl IntoIterator<Item = (String, Vec<u8>)>) -> Desk {
        let mut desk = Desk::open(all, 1_000, [7; 16]);
        desk.link(crate::HERE);
        desk
    }

    /// A window with three tabs, and the files that one from before had of it. An empty tab would go at the next start.
    fn from_before() -> (Desk, BTreeMap<String, Vec<u8>>) {
        let mut desk = open([]);
        for n in 1..=3 {
            let thing = desk.new_tab(Strip::Agent);
            desk.typed(thing, &format!("Words {n}"));
        }
        let mut all: BTreeMap<_, _> = kept(&mut desk).into_iter().map(|it| (it.0, it.1)).collect();
        all.remove(PIECE).expect("it was written");
        let mut places: Value = serde_json::from_slice(&all["places"]).unwrap();
        assert!(
            old().as_object().unwrap().keys().all(|key| places.get(key).is_none()),
            "none of it is a place: {places}"
        );
        places.as_object_mut().unwrap().extend(old().as_object().unwrap().clone());
        all.insert("places".into(), serde_json::to_vec(&places).unwrap());
        (desk, all)
    }

    #[test]
    fn the_places_of_an_older_window_lose_no_tab_and_no_setting() {
        let (was, mut files) = from_before();
        let mut desk = open(files.clone());
        assert_eq!(desk.places, was.places);
        assert_eq!(desk.places.tabs.len(), 3);
        let has = serde_json::to_value(&desk.taste).unwrap();
        for (key, was) in old().as_object().unwrap() {
            assert_eq!(&has[key], was, "{key}");
        }
        assert_eq!(desk.ground(), Ground::Ultra, "who had a black frame keeps it");
        // It is on the disk before the places are written without it.
        let all = kept(&mut desk);
        let at =
            |name: &str| all.iter().position(|it| it.0 == name).unwrap_or_else(|| panic!("{name} was not written"));
        assert!(at(PIECE) < at("places") && all[at(PIECE)].2, "at once, and first");
        // The next start has two files, in any order.
        files.extend(all.into_iter().map(|it| (it.0, it.1)));
        for turned in [false, true] {
            let mut files: Vec<_> = files.clone().into_iter().collect();
            if turned {
                files.reverse();
            }
            let again = open(files);
            assert_eq!((&again.places, &again.taste), (&desk.places, &desk.taste));
        }
    }

    /// Two looks changed their names after 0.0.7. What is kept did not: whoever had one of them has the same colours, also beside
    /// a computer that still has the old names.
    #[test]
    fn a_look_that_changed_its_name_is_the_same_one_as_before() {
        for (kept, ground, name) in [
            (r#"{"black_frame":true,"ground":"ultra"}"#, Ground::Ultra, "Black"),
            (r#"{"black_frame":true,"ground":"black"}"#, Ground::Black, "Ultra black"),
        ] {
            let mut desk = open([]);
            desk.taste = serde_json::from_str(kept).unwrap();
            assert_eq!((desk.ground(), desk.ground().name()), (ground, name), "{kept}");
            let again = serde_json::to_value(&desk.taste).unwrap();
            assert_eq!((&again["ground"], &again["black_frame"]), (&json!(ground.key()), &json!(true)));
            // A press says what is kept. An agent says the name, as a person does.
            let mut desk = open([]);
            assert!(desk.set("frame", ground.key()) && desk.ground() == ground);
            for said in [name.to_owned(), name.to_lowercase()] {
                let mut desk = open([]);
                let answer = desk.sets(Some("frame"), Some(&said)).unwrap();
                assert_eq!(desk.ground(), ground, "{said}: {}", answer.text);
                assert!(answer.text.contains(&format!("is {name} now")), "{}", answer.text);
                let set = answer.set.unwrap();
                assert!(desk.set("frame", &set.was) && desk.ground() == Ground::Night, "it is taken back");
                assert!(desk.set("frame", &set.now) && desk.ground() == ground);
            }
        }
    }

    /// Another agent reads in the step what was set, and says the same again.
    #[test]
    fn what_a_step_says_of_a_look_puts_on_the_same_one() {
        for ground in Ground::ALL.into_iter().filter(|it| *it != Ground::Night) {
            let mut desk = open([]);
            let set = desk.sets(Some("frame"), Some(ground.name())).unwrap().set.unwrap();
            assert_eq!((&*set.name, &*set.now), (ground.name(), ground.key()));
            let mut other = open([]);
            other.sets(Some("frame"), Some(&set.name)).unwrap();
            assert_eq!(other.ground(), ground);
        }
    }

    #[test]
    fn each_ground_is_kept_and_an_older_nova_knows_which_of_its_two_that_is() {
        let of = |taste: Value| {
            let mut desk = open([]);
            desk.taste = serde_json::from_value(taste).unwrap();
            desk
        };
        for ground in Ground::ALL {
            let mut desk = open([]);
            desk.set("frame", ground.key());
            assert_eq!(desk.ground(), ground);
            let mut has = serde_json::to_value(&desk.taste).unwrap();
            assert_eq!(has["black_frame"], matches!(ground, Ground::Ultra | Ground::Black));
            assert_eq!(of(has.clone()).ground(), ground, "the next start");
            // The older one knows only its own word, and the other one is chosen there.
            has["black_frame"] = json!(!ground.is_black());
            assert_eq!(of(has).ground(), if ground.is_black() { Ground::Night } else { Ground::Ultra });
        }
        assert_eq!(of(json!({ "black_frame": true })).ground(), Ground::Ultra);
        assert_eq!(of(json!({})).ground(), Ground::Night);
        let later = of(json!({ "ground": "paper", "silent": true }));
        assert_eq!((later.ground(), later.taste.silent), (Ground::Night, true), "nothing else is lost with it");
    }

    /// Clear where nobody chose, also for who comes from an older Nova, and each step between is kept as it was set.
    #[test]
    fn how_clear_the_glass_is_is_kept_and_an_older_nova_can_be_without_it() {
        let now = |desk: &Desk| desk.setting("glass").map(|it| it.now).unwrap_or_default();
        assert_eq!(now(&open([(PIECE.into(), b"{}".to_vec())])), "clear");
        for (to, is) in [
            ("tinted", "tinted"),
            ("Clear", "clear"),
            ("40%", "40% tinted"),
            ("0", "0% tinted"),
            ("100", "100% tinted"),
            ("35% tinted", "35% tinted"),
        ] {
            let mut desk = open([]);
            assert!(desk.set("glass", to), "{to}");
            assert_eq!(now(&desk), is, "{to}");
            let files: Vec<_> = kept(&mut desk).into_iter().map(|it| (it.0, it.1)).collect();
            assert_eq!(now(&open(files)), is, "the next start");
        }
        let mut desk = open([]);
        for wrong in ["101", "-1", "much", "", "4.5"] {
            assert!(!desk.set("glass", wrong), "{wrong}");
        }
        assert_eq!(now(&desk), "clear");
        // A number that no Nova writes is the nearest one that there is, and nothing else is lost with it.
        let desk = open([(PIECE.into(), br#"{"glass":900,"silent":true}"#.to_vec())]);
        assert_eq!((now(&desk), desk.taste.silent), ("100% tinted".into(), true));
        // Another window hears each step, and the one back to where nobody chose.
        let (mut one, mut other) = (open([]), open([]));
        for to in ["tinted", "30", "clear"] {
            one.set("glass", to);
            let bytes = kept(&mut one).into_iter().find(|it| it.0 == PIECE).unwrap().1;
            let news = one.shares(PIECE, &bytes).unwrap_or_default();
            other.hear_shared(PIECE, &news);
            assert_eq!(now(&other), now(&one), "{to}");
        }
        // An agent sets it in the words of the person, and that is taken back with one press.
        let mut desk = open([]);
        let set = desk.sets(Some("glass"), Some("60%")).unwrap().set.unwrap();
        assert_eq!((now(&desk), &*set.was), ("60% tinted".into(), "clear"));
        assert!(desk.set("glass", &set.was) && now(&desk) == "clear");
        assert!(desk.set("glass", &set.now) && now(&desk) == "60% tinted");
        // It hears that there is more than the two with a name: where it asks for all, and when it said what there is not.
        let all = desk.sets(None, None).unwrap().text;
        let line = all.lines().find(|it| it.starts_with("glass: ")).unwrap();
        assert_eq!(line, "glass: Glass = 60% tinted (Clear, Tinted, or 0% to 100% tinted)");
        let wrong = desk.sets(Some("glass"), Some("foggy")).err().unwrap();
        assert_eq!(wrong, "It can be: Clear, Tinted, or 0% to 100% tinted.");
    }

    #[test]
    fn what_is_set_in_one_window_is_so_in_the_other_at_once_and_its_tabs_stay() {
        let (mut one, mut other) = (open([]), open([]));
        one.new_tab(Strip::Agent);
        other.new_tab(Strip::Agent);
        other.new_tab(Strip::Agent);
        (kept(&mut one), kept(&mut other));
        let tabs = other.places.clone();
        one.set("lines", "3");
        one.resize(1);
        let all = kept(&mut one);
        let [(name, bytes, now)] = &all[..] else {
            panic!("only what was set: {:?}", all.iter().map(|it| &it.0).collect::<Vec<_>>())
        };
        assert_eq!((name.as_str(), *now), (PIECE, false));
        other.hear_taste(bytes);
        assert_eq!((&other.taste, &other.places), (&one.taste, &tabs));
        let outs = other.take();
        assert!(outs.iter().any(|it| matches!(it, Out::Show(Show::Tabs))), "it is drawn");
        assert!(!outs.iter().any(|it| matches!(it, Out::Keep { .. })), "who changed it wrote it down");
        other.hear_taste(bytes);
        assert!(other.take().is_empty(), "nothing is new");
    }

    #[test]
    fn two_windows_that_change_something_at_once_have_both_and_the_later_time() {
        let (mut one, mut other) = (open([]), open([]));
        (kept(&mut one), kept(&mut other));
        one.shares(PIECE, &[]);
        other.shares(PIECE, &[]);
        one.set("lines", "3");
        one.taste.looked = 50;
        other.resize(1);
        other.taste.looked = 70;
        let mut says = |desk: &mut Desk| {
            let bytes = kept(desk).into_iter().find(|it| it.0 == PIECE).unwrap().1;
            desk.shares(PIECE, &bytes).unwrap()
        };
        let (from_one, from_other) = (says(&mut one), says(&mut other));
        let named: Map<String, Value> = serde_json::from_slice(&from_one).unwrap();
        assert_eq!(named.keys().collect::<Vec<_>>(), ["lines", "looked"], "only what changed");
        // Set and not written yet when the news of the other come.
        one.taste.silent = true;
        let disk = [one.hear_shared(PIECE, &from_other), other.hear_shared(PIECE, &from_one)];
        assert_eq!(disk[0], disk[1], "both write the same");
        let late = says(&mut one);
        other.hear_shared(PIECE, &late);
        assert_eq!(one.taste, other.taste);
        assert_eq!((one.taste.looked, one.taste.silent, one.lines()), (70, true, Lines::Three));
        assert_ne!(one.taste.size, None);
    }

    #[test]
    fn two_windows_that_make_groups_at_once_keep_both_after_restart() {
        let (mut one, mut other) = (open([]), open([]));
        for desk in [&mut one, &mut other] {
            kept(desk);
            desk.shares(PIECE, &[]);
        }
        one.make_group("Winter");
        other.make_group("Autumn");
        let news = |desk: &mut Desk| {
            kept(desk);
            desk.shares(PIECE, &[]).unwrap()
        };
        let (a, b) = (news(&mut one), news(&mut other));
        let disk = one.hear_shared(PIECE, &b);
        assert_eq!(open([(PIECE.into(), disk.clone())]).own_groups(), ["Autumn", "Winter"]);
        assert_eq!(disk, other.hear_shared(PIECE, &a));
        one.drop_group("Winter");
        other.hear_shared(PIECE, &news(&mut one));
        assert_eq!(other.own_groups(), ["Autumn"]);
    }

    #[test]
    fn favourites_that_two_windows_change_at_once_are_all_kept() {
        let star = |id: &str| ("codex".to_owned(), Some(id.to_owned()));
        let files = [(STARS.to_owned(), serde_json::to_vec(&[star("old")]).unwrap())];
        let (mut one, mut other) = (open(files.clone()), open(files));
        // As `star_model` leaves it: one puts two and takes one of them again, the other takes the old one.
        one.stars.push(star("new"));
        one.taste_was.stars.extend([(star("new"), true), (star("gone"), true), (star("gone"), false)]);
        other.stars.clear();
        other.taste_was.stars.push((star("old"), false));
        let (from_one, from_other) = (one.shares(STARS, b"").unwrap(), other.shares(STARS, b"").unwrap());
        let disk = [one.hear_shared(STARS, &from_other), other.hear_shared(STARS, &from_one)];
        assert_eq!((&one.stars, &other.stars), (&vec![star("new")], &vec![star("new")]));
        assert_eq!(disk[0], disk[1], "both write the same");
        assert!(one.shares(STARS, b"").is_none(), "it is said once");
    }

    #[test]
    fn a_broken_file_is_kept_beside_and_said() {
        let (_, mut files) = from_before();
        files.insert(PIECE.into(), b"{".to_vec());
        let mut desk = open(files);
        assert_eq!(desk.places.tabs.len(), 3);
        assert!(kept(&mut desk).iter().any(|it| it.0 == format!("unread-{PIECE}") && it.1 == b"{"));
    }
}
