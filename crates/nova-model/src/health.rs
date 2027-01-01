//! How one part of what Nova is connected to stands, as that part itself just answered. What nobody saw is not said.
//!
//! Each part is one question with one answer of its own, so one that hangs holds up nobody.

use crate::{AgentInfo, JobId, Ms, ServerId, Spent, ThingId};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// An answer that takes longer than this is none.
pub const PATIENCE_MS: u64 = 10_000;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// The engine and its computer: it can write, and there is room.
    Here,
    /// What `Pick::agent` holds.
    Agent(String),
    Server(ServerId),
    Github,
    /// The way that phones and other computers take.
    Relay,
}

/// What is to be done about it follows from this alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Is {
    Good,
    /// Nobody uses it yet, so nothing is wrong with it.
    Unused,
    Missing,
    SignedOut,
    /// It works. An engine from before said so of a program that was below a number of its own, which says nothing about
    /// whether there is a newer one.
    Old,
    /// It did not answer in time.
    Silent,
    Wrong,
}

impl Is {
    pub fn words(self) -> &'static str {
        match self {
            Self::Good => "good",
            Self::Unused => "not used",
            Self::Missing => "not on this computer",
            Self::SignedOut => "not signed in",
            Self::Old => "good",
            Self::Silent => "no answer",
            Self::Wrong => "does not work",
        }
    }
}

/// How busy a computer is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Load {
    /// Of all processors together, 0 to 1, since the last time.
    pub busy: f32,
    /// So many processors it has.
    pub cores: u32,
    /// Memory in use and in all, in gigabytes as the system itself counts them.
    pub used: f32,
    pub all: f32,
    /// Bytes a second that come in and go out.
    pub net: [f32; 2],
    /// Room that is free on the disk of the person, and all of it, in billions of bytes. One from before this says nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk: Option<[f32; 2]>,
}

/// Whose a program or a folder of a computer is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// The engine and its windows.
    Nova,
    /// The web pages in them.
    Pages,
    /// The agent of this session with its own helpers, or the shell of this terminal.
    Session(ThingId),
    /// What runs for a session without its turn.
    Job { thing: ThingId, job: JobId },
    /// The copies of projects that helpers work in.
    Copies,
    /// Models that were converted to be shown, and are again when they are needed. `Act::Clear` takes them away.
    Previews,
    /// No program and no folder: so many compilers of agents pause until there is memory for them again.
    Waits(u32),
    /// Another program of this computer, by its name. Empty: all that are not named, and to another computer all of them.
    Other(String),
    /// Of a later version.
    #[serde(untagged)]
    Unknown(Value),
}

/// What one of them takes now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Takes {
    pub by: By,
    /// Of all processors together, 0 to 1. A folder takes none.
    pub busy: f32,
    /// Gigabytes, of memory or of the disk, each counted as in `Load`.
    pub size: f32,
}

/// Something that takes memory in an engine: what it is, how many of them, and how many bytes they have together.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Weight {
    pub what: String,
    pub many: u64,
    pub bytes: u64,
}

/// What an engine holds in memory. Kinds, how many and how large, and never a word of a person.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    /// The largest first.
    pub owners: Vec<Weight>,
    /// All that is in use, and what was let go of and is not given back to the system. In bytes, where the system tells it.
    pub used: Option<u64>,
    pub free: Option<u64>,
}

/// How much of the plan that an agent's program is signed in with is used, as that program said it itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Used {
    /// What `Pick::agent` holds, with the account as `account_key` writes it.
    pub agent: String,
    pub at: Ms,
    pub spans: Vec<Span>,
    /// What the program calls the plan: "max". Empty when it does not say it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub plan: String,
    /// Plans of other makers that this program is signed in with. No session waits until one of them begins anew.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<Theirs>,
    /// What the plan counts in a unit of its own and not as a part of a stretch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amounts: Vec<Amount>,
    /// Why it did not say it when it was asked last, in its own words. All else is then from `at`, when it did.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub no: String,
    /// Of whom it is, as `Who::mark`. Nothing: nobody could tell, or an older Nova asked it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<u16>,
}

/// The plan of another maker.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theirs {
    /// What a person calls that maker's: "Claude". With a number when the program has several sign-ins there: "Claude 2".
    pub of: String,
    /// "Max 5x". Empty when nobody says it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub plan: String,
    pub spans: Vec<Span>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amounts: Vec<Amount>,
    #[serde(default, skip_serializing_if = "Whose::is_untold")]
    pub whose: Whose,
    /// The agent that is signed in at that maker by itself, and who is signed in here. The engine makes `whose` of it.
    #[serde(skip)]
    pub who: Option<(String, Who)>,
}

/// Whether the agent of that maker spends the same plan.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Whose {
    /// One of the two does not say who is signed in.
    #[default]
    Untold,
    /// The one of this sign-in, as `Used::agent` has it.
    Same(String),
    /// Of none of the sign-ins of this agent.
    Another(String),
}

impl Whose {
    fn is_untold(&self) -> bool {
        *self == Self::Untold
    }
}

/// Who is signed in, as numbers that mean something only beside the key they were made with. They are in no log and go to
/// no window and no other computer.
#[derive(Clone, Copy, Debug, Default, Eq, Serialize, Deserialize)]
pub struct Who {
    pub mail: u64,
    /// One address can be in several of them, each with a plan of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<u64>,
    /// This one goes to the person's own windows, for it is the same on every computer: with it two accounts of theirs are
    /// told apart. It is so short that a name cannot be read out of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<u16>,
}

/// The mark says nothing that the others do not, and what was kept before there was one has none.
impl PartialEq for Who {
    fn eq(&self, it: &Self) -> bool {
        (self.mail, self.org, self.plan) == (it.mail, it.org, it.plan)
    }
}

impl Who {
    /// Nothing when what both say does not prove it.
    pub fn same(self, it: Self) -> Option<bool> {
        match (self.org.zip(it.org), self.plan.zip(it.plan)) {
            _ if self.mail != it.mail => Some(false),
            (Some((a, b)), _) => Some(a == b),
            (None, Some((a, b))) if a == b => Some(true),
            _ => None,
        }
    }

    /// Whether all that both say is the same. Where neither says more than an address, that is all there is to go by.
    pub fn is(self, it: Self) -> bool {
        self == it || self.same(it) == Some(true)
    }
}

/// So much of something that a plan counts: 120 of 300 requests this month, or 42 credits that are left. What its program does
/// not say is not here, and is not none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Amount {
    /// What it is for, where its program says that: "Extra usage".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// "credits", "requests", or the short name of a currency: "usd". Empty when its program does not say it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    /// These are in thousandths of the unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<u64>,
    /// How long the stretch is that it counts for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
    /// Then it begins anew.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Ms>,
}

/// One of the stretches of time that a plan counts in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    /// How long it is. Nothing when the program does not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
    /// It counts only this model, or this group of them, by its name for the person: "Opus", "Claude and GPT". Empty: all.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    pub percent: u8,
    /// Then it begins anew.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Ms>,
}

impl Span {
    /// Whether it counts the model that its program calls so. Of a group each is named.
    pub fn counts(&self, model: &str) -> bool {
        let model = model.to_lowercase();
        self.model.is_empty() || self.model.to_lowercase().split(" and ").any(|it| model.contains(it))
    }
}

/// How fast a model was here: so much it wrote in so much time of its own, in which nothing ran and nobody was asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pace {
    /// What `Pick::agent` holds.
    pub agent: String,
    /// As its program calls it.
    pub model: String,
    pub tokens: u64,
    pub ms: u64,
}

/// So long is one stretch of `Spending`, and every place on earth begins its day with one.
pub const QUARTER: Ms = 15 * 60_000;

/// Kinds of tokens that a program did not tell of an answer, or of some of many. Such a number is less than what it was, and
/// where it is 0 nobody knows it at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Untold {
    #[serde(skip_serializing_if = "is_not")]
    pub kept: bool,
    #[serde(skip_serializing_if = "is_not")]
    pub cached: bool,
    #[serde(skip_serializing_if = "is_not")]
    pub thought: bool,
    /// How much of the sum was read, and how much was written.
    #[serde(skip_serializing_if = "is_not")]
    pub wrote: bool,
}

impl Untold {
    pub fn any(&self) -> bool {
        *self != Self::default()
    }

    pub fn bits(self) -> u8 {
        [self.kept, self.cached, self.thought, self.wrote].iter().rev().fold(0, |all, it| all << 1 | u8::from(*it))
    }

    pub fn of(bits: u8) -> Self {
        let [kept, cached, thought, wrote] = [0, 1, 2, 3].map(|n| bits >> n & 1 == 1);
        Self { kept, cached, thought, wrote }
    }
}

fn is_not(it: &bool) -> bool {
    !it
}

/// The tokens of one answer or of many, each kind by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    /// Read for the first time, and not kept.
    pub input: u64,
    /// Read for the first time and written into the cache.
    pub kept: u64,
    /// Of `kept`, what stays there for an hour and not for five minutes.
    pub hour: u64,
    /// Read again from the cache.
    pub cached: u64,
    pub wrote: u64,
    /// Of `wrote`, what it thought.
    pub thought: u64,
    pub untold: Untold,
}

impl Tokens {
    /// All but what came from the cache, as `Spending::tokens` counts.
    pub fn fresh(&self) -> u64 {
        self.input + self.kept + self.wrote
    }

    /// Of what an agent said that it used. What was read again is a part of its `input`.
    pub fn of(spent: &Spent) -> Self {
        let read = spent.input.zip(spent.cached).map_or(0, |(all, cached)| all.saturating_sub(cached));
        let (kept, wrote) = (spent.kept.unwrap_or(0).min(read), spent.output.unwrap_or(0));
        let untold = Untold {
            kept: spent.kept.is_none(),
            cached: spent.cached.is_none(),
            thought: spent.thought.is_none(),
            wrote: false,
        };
        let (cached, thought) = (spent.cached.unwrap_or(0), spent.thought.unwrap_or(0).min(wrote));
        Self { input: read - kept, kept, hour: 0, cached, wrote, thought, untold }
    }

    /// There is nothing, whether that was told or not.
    pub fn is_none(&self) -> bool {
        self.fresh() + self.cached == 0
    }

    /// Both together. What one of them does not tell, both do not.
    pub fn adds(&mut self, by: Self) {
        self.each(by, u64::wrapping_add);
        self.untold = Untold::of(self.untold.bits() | by.untold.bits());
    }

    pub fn each(&mut self, by: Self, mut with: impl FnMut(u64, u64) -> u64) {
        for (it, by) in [
            (&mut self.input, by.input),
            (&mut self.kept, by.kept),
            (&mut self.hour, by.hour),
            (&mut self.cached, by.cached),
            (&mut self.wrote, by.wrote),
            (&mut self.thought, by.thought),
        ] {
            *it = with(*it, by);
        }
    }
}

/// The tokens that a model read and wrote in one quarter of an hour, as far as its program said them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spending {
    /// What `Pick::agent` holds, with the account as `account_key` writes it.
    pub agent: String,
    /// As its program calls it. Empty when it did not say it.
    pub model: String,
    /// When that quarter began.
    pub at: Ms,
    /// What it read for the first time and what it wrote. Everything processed is this and `cached`.
    pub tokens: u64,
    /// What it read again from the cache beside that. Nothing: none, or an older engine that does not say it.
    #[serde(default, skip_serializing_if = "none")]
    pub cached: u64,
    /// Of `tokens`, what was written into the cache.
    #[serde(default, skip_serializing_if = "none")]
    pub kept: u64,
    /// Of `tokens`, what the model wrote. The rest was read for the first time and not kept.
    #[serde(default, skip_serializing_if = "none")]
    pub wrote: u64,
    /// Of `wrote`, what it thought.
    #[serde(default, skip_serializing_if = "none")]
    pub thought: u64,
    /// Which of these were not told, by at least one of the answers. An older engine does not say it.
    #[serde(default, skip_serializing_if = "told")]
    pub untold: Untold,
    /// What all of it costs at the list prices of the makers, in millionths of a dollar. `None`: nobody knows, and that is
    /// not nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<u64>,
    /// In which session. An older engine does not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thing: Option<ThingId>,
    /// What that cost in millionths of a dollar, as its program said it. Who pays for a plan does not pay this.
    #[serde(default, skip_serializing_if = "none")]
    pub cost: u64,
}

impl Spending {
    pub fn puts(&mut self, it: Tokens) {
        (self.tokens, self.cached) = (it.fresh(), it.cached);
        (self.kept, self.wrote, self.thought) = (it.kept, it.wrote, it.thought);
        self.untold = it.untold;
    }
}

fn told(it: &Untold) -> bool {
    !it.any()
}

fn none(it: &u64) -> bool {
    *it == 0
}

/// The same from what the programs of agents wrote down themselves.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Logged {
    /// In sessions that Nova did not have.
    pub elsewhere: Vec<Spending>,
    /// Of that, what may have been in Nova before it kept the names of all its sessions. Nobody can tell.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsure: Vec<Spending>,
    /// In threads of Nova that were deleted since.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<Spending>,
    /// How much of the logs was read, of a hundred. Until then this is a part of it, the last days first.
    pub read: u8,
    /// Whose numbers are not all there, because its program deletes its logs after a while and nobody had read them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub begins: Vec<Begins>,
    /// How many sessions there were, of Nova and elsewhere. Only a window of a version before this one shows it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sessions: Vec<Ran>,
}

/// So many different sessions said something in this quarter of an hour and nothing after it. Every stretch that is shown ends
/// now, so all from its start on are those that were in it, each once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ran {
    /// What `Pick::agent` holds, with the account as `account_key` writes it.
    pub agent: String,
    pub at: Ms,
    pub many: u64,
}

/// From then on all is known that this one used, and before that only a part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Begins {
    /// What `Pick::agent` holds, with the account as `account_key` writes it.
    pub agent: String,
    pub at: Ms,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub part: Part,
    pub is: Is,
    /// What was seen, and which causes that leaves out. For the person at this computer: a server's own words or a
    /// folder can stand in it.
    pub words: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    pub took_ms: u64,
    /// Of a computer: what Nova does there by itself and what broke again and again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub breaks: Vec<String>,
}

/// A phone, a tablet or another computer that came in through the other door.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    /// Its public id at that door.
    pub id: String,
    /// What it says that it is: "iPhone".
    pub name: String,
    /// It has a window open now.
    pub here: bool,
    /// When something last came from it.
    pub heard: Ms,
}

impl AgentInfo {
    /// The same from the list and from a check.
    pub fn is(&self) -> Is {
        match (&self.version, self.signed_in) {
            (None, _) if self.waits => Is::Unused,
            (None, _) => Is::Missing,
            (_, Some(false)) => Is::SignedOut,
            _ if self.catalog_failed => Is::Wrong,
            // One that has a command to sign in and does not say whether somebody did.
            (_, None) if self.says_who => Is::Wrong,
            _ => Is::Good,
        }
    }

    /// It names no model, and nobody is signed in: that would bring some.
    pub fn lacks_model(&self) -> bool {
        self.is() == Is::Wrong && self.catalog_failed && self.signed_in.is_none()
    }

    /// It is there and has not said how it is, perhaps only because it is slow.
    pub fn silent(&self) -> bool {
        self.is() == Is::Wrong && !self.catalog_failed
    }
}

/// Who answers when nobody chose.
#[derive(Clone, Copy, Debug)]
pub enum First<'a> {
    Is(&'a AgentInfo),
    /// This one stands earlier and may still say that it can. It is never passed over because another one was quicker.
    Waits(&'a AgentInfo),
    Nobody,
}

/// The first in their order that can answer.
pub fn first(all: &[AgentInfo]) -> First<'_> {
    for it in all {
        match it.is() {
            Is::Good | Is::Old => return First::Is(it),
            Is::Wrong if it.catalog_failed => {}
            Is::Wrong | Is::Silent => return First::Waits(it),
            Is::Unused | Is::Missing | Is::SignedOut => {}
        }
    }
    First::Nobody
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Can;

    fn agent(version: Option<&str>, signed_in: Option<bool>, says_who: bool) -> AgentInfo {
        AgentInfo {
            name: "a".into(),
            label: "A".into(),
            version: version.map(Into::into),
            signed_in,
            models: vec![],
            can: Can::default(),
            says_who,
            sign_in: String::new(),
            ..AgentInfo::default()
        }
    }

    #[test]
    fn a_version_alone_does_not_say_that_somebody_is_signed_in() {
        assert_eq!(agent(None, None, true).is(), Is::Missing);
        assert_eq!(agent(Some("2.1.300"), Some(false), true).is(), Is::SignedOut);
        assert_eq!(agent(Some("2.1.300"), None, true).is(), Is::Wrong);
        assert_eq!(agent(Some("2.1.300"), None, false).is(), Is::Good, "one that never says it is not blamed");
        assert_eq!(agent(Some("2.1.300"), Some(true), true).is(), Is::Good);
    }

    /// An engine of before still says what it was tried with. No number of Nova's own makes a program old.
    #[test]
    fn no_version_is_old_by_itself() {
        for version in ["0.0.1", "2.1.290", "10.0", "nightly", ""] {
            let said = serde_json::json!({"name": "a", "label": "A", "version": version, "signed_in": true, "models": [],
                "can": Can::default(), "tried": "2.1.300"});
            let it: AgentInfo = serde_json::from_value(said).unwrap();
            assert_eq!(it.is(), Is::Good, "{version:?}");
        }
    }
}
