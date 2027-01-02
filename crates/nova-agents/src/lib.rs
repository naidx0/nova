//! One thin driver per agent program, all turned into the same events. A driver starts the vendor's own program and
//! speaks its protocol. It never reads, copies or sends that program's sign-in, and says plainly what it cannot do.

mod acp;
mod claude;
mod codex;
mod conversation;
mod counted;
pub mod ends;
mod limits;
mod logs;
pub mod makers;
mod omp;
pub mod pauses;
pub mod process;
mod reads;
pub mod runs;
mod serves;
mod skills;
mod straight;
mod talk;
pub mod transcript;
pub mod updates;
mod words;

pub use acp::{Acp, COUNTS_DEVIN};
pub use claude::Claude;
pub use codex::Codex;
pub use conversation::Conversation;
pub use counted::{Reach, counts};
pub use limits::{Key, who};
pub use logs::{Are, GROK, Logs, Memo, Reads, Rows, Said, Talk, grok, grok_counts, priced_as};
use nova_model::health::{Span, Used, Who};
use nova_model::{
    AgentInfo, Answer, AskKind, Call, Can, Compacted, Fill, ModelInfo, Ms, Pick, Plan, Reason, Rights, Slash, Spent,
    Wants, Why,
};
pub use omp::Omp;
pub use reads::Read;
pub use skills::SKILLS;
use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
};
pub use straight::Straight;
pub use talk::holds;
use tokio::sync::mpsc;
pub use words::{
    Away, THEIRS, copy_at, copy_of, is_copy, is_outside, made_no_copy, no_copy, opens_no_copy, opens_outside, original,
    place, proven, ran, talk_is_gone,
};

pub type Later<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Every agent Nova can start. `more` are the ones the person named; one with a known name takes its place.
pub fn agents(more: Vec<Acp>) -> Vec<Arc<dyn Agent>> {
    let known = Acp::known().into_iter().filter(|known| !more.iter().any(|own| own.name == known.name));
    let mut all: Vec<Arc<dyn Agent>> =
        vec![Arc::new(Claude::default()), Arc::new(Codex::default()), Arc::new(Omp::default())];
    all.extend(known.collect::<Vec<_>>().into_iter().chain(more).map(|acp| Arc::new(acp) as Arc<dyn Agent>));
    all
}

/// All that it can: what its program told, and what its driver knows without asking.
pub fn can(agent: &dyn Agent, told: Can) -> Can {
    let shown = |it: bool| it || !agent.shows_what_it_holds();
    Can {
        holds_asks: agent.holds(Rights::Asks) && shown(told.holds_asks),
        holds_reads: agent.holds(Rights::Reads) && shown(told.holds_reads),
        holds_auto: agent.holds(Rights::Auto) && shown(told.holds_auto),
        alone: agent.keeps_to_the_folder(),
        rooms: agent.keeps_to_the_folder() && !agent.tells_own(),
        // No folder of this name is there, so nothing is written.
        accounts: agent.at(Path::new("")).is_some(),
        signs_out: agent.help().sign_out.is_some(),
        own_first: agent.own_first(),
        ..told
    }
}

/// What it is told where the person chose this. The check of its maker is for its own talk with them: where nobody is there, or
/// others are, it asks first, and so does one that has no such check.
pub fn told(agent: &dyn Agent, rights: Rights, guarded: bool) -> Rights {
    if rights == Rights::Auto && (guarded || !agent.holds(rights)) { Rights::Asks } else { rights }
}

/// Before it was asked.
fn unasked(name: &str, label: &str, can: Can) -> AgentInfo {
    AgentInfo { name: name.into(), label: label.into(), can, says_who: true, ..AgentInfo::default() }
}

pub trait Agent: Send + Sync {
    /// What `Pick::agent` holds: `claude`, `codex`, `omp`, or the name of an ACP agent.
    fn name(&self) -> &str;
    /// What a person calls it. Every sentence for them has this one.
    fn label(&self) -> String {
        self.name().into()
    }
    /// Is it here, is it signed in, which models. From the program's own answers only.
    fn look(&self) -> Later<'_, AgentInfo>;
    /// The name of its program, as `process::find` takes it.
    fn program(&self) -> Option<&Path> {
        None
    }
    /// A talk can open with free models, without confirming any sign-in.
    fn opens_without_sign_in(&self) -> bool {
        false
    }

    /// Its catalog gives efforts only for the selected model.
    fn efforts_one_at_a_time(&self) -> bool {
        false
    }

    /// Nova waits for the person to add it before asking how it is.
    fn waits_to_be_added(&self) -> bool {
        false
    }
    /// Whether its program says what it left running after a turn (`Event::Left`).
    fn says_what_it_left(&self) -> bool {
        false
    }
    /// Whether that has its commands in it, too. If not, the system is asked for them.
    fn says_its_commands(&self) -> bool {
        self.says_what_it_left()
    }

    /// Whether the first model of its list is the one that its program takes by itself.
    fn own_first(&self) -> bool {
        false
    }

    /// Whether it can be `guarded`: it asks before it reads or runs anything beyond the folder. One that cannot does not
    /// work where others are in the room.
    fn keeps_to_the_folder(&self) -> bool {
        false
    }

    /// Whether its program tells every talk what the person wrote for themselves, and nothing keeps that out. Then it does
    /// not work where others are in the room. It can change at any time.
    fn tells_own(&self) -> bool {
        false
    }

    /// Whether its program can be told so. One that cannot does not work while it is set, but for `Auto`: see `told`.
    fn holds(&self, rights: Rights) -> bool {
        rights == Rights::All
    }

    /// Whether only its program, when it was asked, shows that this version of it can be told so. Then `look` says it.
    fn shows_what_it_holds(&self) -> bool {
        false
    }

    /// Whether its program can begin a talk with all that was said in another one: `copy_of`. One that cannot is told it.
    fn forks(&self) -> bool {
        false
    }

    /// How many bytes the file is that its program keeps of this talk, for the one whose program reads all of it at each start.
    fn weighs(&self, _resume: &str) -> Option<u64> {
        None
    }

    /// Whether it takes `about` anew when it goes on with an old talk. Else what it was told once stays in there.
    fn hears_anew(&self) -> bool {
        true
    }

    /// Whether it takes that, and yet goes by what it was told at the start of the talk until all of it is summed up.
    /// Only what was seen of the real one says yes.
    fn keeps_start(&self) -> bool {
        false
    }

    /// Whether its program can wait for a first message that perhaps never comes, and then leaves nothing in its history.
    /// Only what was seen of the real one says yes.
    fn waits_unseen(&self) -> bool {
        false
    }

    /// Whether it can work without a sign-in, and its command says all the same that nobody is signed in.
    fn works_without(&self) -> bool {
        false
    }

    /// What is used of the plan it is signed in with, without a turn. It starts the program for it. Whose it is and when it
    /// was said is for the caller to add.
    fn plan(&self) -> Later<'_, Option<Used>> {
        Box::pin(async { None })
    }

    /// Whose plan that is, to know it again where another program spends it too.
    fn who(&self, _key: Key) -> Later<'_, Option<Who>> {
        Box::pin(async { None })
    }

    /// It says nothing of its plan while it works (`Event::Used`), and has to be asked after a turn.
    fn plan_after(&self) -> bool {
        false
    }

    /// What its program does in this folder for a word behind `/`, as it says so itself. It starts the program for it, and
    /// nothing is said to a model.
    fn slashes(&self, _folder: PathBuf) -> Later<'_, Vec<Slash>> {
        Box::pin(async { vec![] })
    }

    /// What its program says only in a talk, so neither `look` nor `slashes` has it. This opens an empty one in the folder, and
    /// some start the person's own servers for each. So nobody calls it only to look. Nothing: it has no such thing, or did
    /// not answer. `slashes`: what it does behind `/` is wanted too, which some say a while after the rest, or never.
    fn opens(&self, _folder: PathBuf, _slashes: bool) -> Later<'_, Option<Opened>> {
        Box::pin(async { None })
    }

    /// The same program for another sign-in of the person: everything of that one lies in this folder, which the program
    /// itself fills. Only where its maker says how. Nothing: it can have one.
    fn at(&self, _home: &Path) -> Option<Arc<dyn Agent>> {
        None
    }

    /// What its program wrote down of the sessions of this sign-in, also of those that somebody had elsewhere. Only where its
    /// lines say how much each answer took. `home` is the person's.
    fn logs(&self, _home: &Path) -> Option<Logs> {
        None
    }

    /// The folder that its program keeps, for the person to look into. Nova only says where it is.
    fn kept(&self) -> Option<PathBuf> {
        None
    }

    /// Whether somebody is signed in, without the rest of `look`.
    fn signed_in(&self) -> Later<'_, Option<bool>> {
        Box::pin(async { self.look().await.signed_in })
    }

    /// How a person signs in, and where they get the program.
    fn help(&self) -> Help {
        Help::default()
    }

    /// Runs what `help` says for signing out. True: its program says that it did. Nobody hears what else it says, for that can
    /// name the account.
    fn signs_out(&self) -> Later<'_, bool> {
        Box::pin(async { false })
    }

    /// The same for one of the plans of others that it works with, see `nova_model::plan_of`.
    fn signs_out_of(&self, _plan: String) -> Later<'_, bool> {
        Box::pin(async { false })
    }

    /// One answer in words to one question, with nothing to act with: no tools, no files, nothing kept. An agent that
    /// cannot promise that says nothing.
    fn think(&self, _question: String) -> Later<'_, Option<String>> {
        Box::pin(async { None })
    }

    /// Who runs the models that `read` asks, as "Anthropic". Empty where that hangs on the model, and nothing when it
    /// cannot.
    fn reads(&self) -> Option<&'static str> {
        None
    }

    /// The same for words that strangers wrote: with the model that the person chose, with not one tool, and with what it
    /// took. Nothing when it did not come to an end, as at a limit.
    fn read(&self, _question: String, _model: Option<String>) -> Later<'_, Option<Read>> {
        Box::pin(async { None })
    }

    /// Starts the program for one thread. The first event is `Ready` or `Gone`.
    fn start(&self, start: Start) -> Later<'_, Session>;
}

/// What a program says once a talk is open.
#[derive(Clone, Debug, Default)]
pub struct Opened {
    /// Nothing: it does not say so there either.
    pub signed_in: Option<bool>,
    pub models: Vec<ModelInfo>,
    pub slashes: Vec<Slash>,
}

/// What helps when an agent cannot work. What nobody knows is nothing.
#[derive(Clone, Debug, Default)]
pub struct Help {
    /// The command that does it in a terminal, and ends when it is done.
    pub sign_in: Option<String>,
    /// The one that signs out again.
    pub sign_out: Option<String>,
    /// A page.
    pub get: Option<&'static str>,
    /// It works with the models of others. Who is not signed in has given it none yet.
    pub no_model: bool,
}

/// Only the starting computer knows the full path. Some programs discover even the ones switched off.
#[derive(Clone, PartialEq, Eq)]
pub struct SkillFile {
    pub skill: nova_model::Skill,
    pub file: PathBuf,
    pub on: bool,
}

pub struct Start {
    pub folder: PathBuf,
    pub pick: Pick,
    /// What `Ready` gave last time, to go on with the same talk. Or `copy_of` a session that Nova did not begin: `Ready` says
    /// the same back until there is a copy, and a driver whose program makes none lets it hear nothing and is `Gone`.
    pub resume: Option<String>,
    /// Said to the agent before anything else.
    pub about: String,
    pub skills: Arc<[SkillFile]>,
    /// Nova's own tools for this agent.
    pub tools: Option<Tools>,
    /// Others are in the room, or nobody is there: what goes beyond work on the files of the folder is asked for, not just done.
    pub guarded: bool,
    /// Others can read what it says. So nothing goes in that the person wrote for themselves.
    pub others: bool,
    /// What the person lets every agent on this computer do.
    pub rights: Rights,
    /// Somebody wants to be offered what to say next after each turn (`Event::Offers`). That is one more short request.
    pub offers: bool,
}

/// A program that speaks MCP over stdin and stdout.
pub struct Tools {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// What it proves itself with. It never stands in arguments: everybody on the computer can read those.
    pub env: Vec<(String, String)>,
}

/// A running program. Dropping it ends the program and everything it started.
pub struct Session {
    pub tell: mpsc::Sender<Tell>,
    pub events: mpsc::Receiver<Event>,
    pub straight: Straight,
}

impl Session {
    /// Ends the program, and comes back once nothing of it is left.
    pub async fn ends(self) {
        let Self { tell, mut events, .. } = self;
        drop(tell);
        while events.recv().await.is_some() {}
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Tell {
    /// A prompt. The next one goes after its `Ended`. `key` is yours, a new one each time, best a UUID: `Began` and
    /// `Ended` name the prompt by it.
    Say {
        key: String,
        text: String,
        files: Vec<PathBuf>,
        pick: Pick,
    },
    /// Into the running turn. Only when `Can::steer`. `Event::Steered` has the same `key` and says what became of it.
    Steer {
        key: String,
        text: String,
        files: Vec<PathBuf>,
    },
    /// To the helper that this call started, while it works: only when `Can::tells_helper`. As with `Steer`.
    ToHelper {
        key: String,
        part: String,
        text: String,
    },
    /// Not into the turn any more, if it has not read it yet: only when `Can::take_back`. Its `Event::Steered` says which.
    TakeBack {
        key: String,
    },
    /// It makes its memory of the talk shorter. It has a key and one end as a prompt has, and says no words. Only when
    /// `Can::shorten`.
    Shorten {
        key: String,
    },
    /// These are the first words of the person about something new: what would its program call this talk? `Event::Named`
    /// says so, at any time.
    Name(String),
    Stop,
    /// This command is to end, and the turn goes on. Its end comes as any other does. When it does not end it is told again,
    /// with `NOT_ENDED` for its result.
    StopCall(String),
    /// The turn that runs has no prompt, and nothing comes of it: it is over. What it runs goes on behind it.
    Over,
    /// `key` is the one its `Event::Ask` had.
    Answer {
        key: String,
        answer: Answer,
    },
    /// No to that question, and what the agent is to do in its place. Not the person said so, and these words say that.
    Instead {
        key: String,
        words: String,
    },
}

/// What a program did. `part` is the program's own name for a stretch of words or a call, unique in the session.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// It is there. `resume` finds this talk again. A program keeps a talk only once something was said in it, so this
    /// comes again when `resume` or the model gets known or changes.
    Ready {
        resume: Option<String>,
        model: Option<String>,
    },
    /// A turn has really started. With a key the program said that it answers this prompt, so the prompt was taken.
    /// Without one it is a turn of its own: the agent woke by itself, say because a command it left running has ended.
    /// A prompt that waits meanwhile, or gets into that turn later, has a `Began` of its own. One turn runs at a time.
    Began(Option<String>),
    /// This helper works at the maker of its agent, on no computer that Nova knows. Only within `Helper`.
    Cloud,
    /// What the person said to a helper itself, where it stands in its talk. Only within `Helper`.
    Heard(String),
    /// Taken means that the agent reads it now, as far as its program says when. Of words to a helper it comes only when that is
    /// known: when their program ends before, nobody can say it. Not taken: the words did not reach the
    /// agent, because they came too late or were taken back, and can be said in the next turn.
    Steered {
        key: String,
        taken: bool,
    },
    /// In the place of `Steered`: the agent has these words, and was told right behind them to leave them out.
    LeftOut(String),
    /// These were to be taken back, and its program could not do that. What became of them comes later, as `Steered`.
    NotBack(String),
    Words {
        part: String,
        more: String,
    },
    Thought {
        part: String,
        more: String,
    },
    /// What goes on right behind these words may go into the talk without a word here, see `Straight::opens`. It has this number.
    /// Only after `Straight::wants`.
    Straight(u64),
    /// What came as this thought is none: it said it to the person between two steps.
    Says(String),
    /// It thinks, and its program has no words for that yet, or never gives any. Told again as a sign that it still does.
    Thinks,
    /// The model gave no answer, or broke off in the middle of one, and its program asks it again by itself.
    Again {
        /// In two or three words. Nothing where nobody can tell.
        why: String,
        /// So long it waits first, as far as it says.
        wait: Ms,
        /// Which time that is, and how often it does so at most.
        nth: Option<(u32, u32)>,
    },
    /// A call began, changed or ended. The whole call each time. One that is `behind` also between turns.
    Call {
        part: String,
        call: Call,
    },
    /// What a helper within the program says and does, as it comes: `part` is the call that started it, and `Began` holds
    /// what it was asked. Its end is the end of that call.
    Helper {
        part: String,
        event: Box<Event>,
    },
    /// With its own tool it wrote to a helper within its program: the call that started that one, when it is known, and
    /// else what it called it. `no`: why that did not arrive.
    Told {
        helper: Option<String>,
        name: String,
        text: String,
        no: Option<String>,
    },
    Plan(Plan),
    /// What its program calls the place at which this turn ends, for a copy that goes up to here: `copy_at`. Right before the end
    /// of the turn, and only where the program can begin at one.
    Place(String),
    /// The limit that ends this turn is one of credits or money, or its program does not say which. An hour can stand beside it all
    /// the same. Only before the end of the turn.
    Pays,
    /// Why the request failed that ends this turn, where the program or its provider says so. Only right before that end, which
    /// has the words for it.
    Refused(Reason),
    /// `text` is the question, `why` its reason. It waits until answered or the turn ends.
    Ask {
        key: String,
        kind: AskKind,
        text: String,
        why: String,
        wants: Wants,
        /// The call that started the helper who asks, when its program says so. Else nobody guesses.
        helper: Option<String>,
        /// It is about a browser that is not Nova's: the address, as far as it says one.
        site: Option<Away>,
    },
    /// The program does not want to know this any more, by the key of the question.
    NotAsked(String),
    /// A question that it does not wait for. It stands beyond the turn, and the answer is something the person says.
    Question {
        text: String,
        options: Vec<String>,
    },
    Spent(Spent),
    /// How full its memory is now, at any time. `shortened` is for the host to count.
    Fill(Fill),
    /// What is used of the plan it is signed in with, and what that is called. At any time.
    Used(Vec<Span>, String),
    /// It begins to make its memory shorter in the middle of its work, or is through with that, however it went.
    Shortens(bool),
    /// It made its memory shorter, by itself or because it was told to. At any time.
    Shortened(Compacted),
    /// So much is left in its memory since it made that shorter last, from a program that says so only when it is asked.
    Measured(u64),
    /// Whether somebody is signed in, and the models as they are before anybody chose one, from a program that says so only
    /// in a talk (`Agent::opens`). No models: it named none here. No status: a model list alone proves no sign-in.
    Who {
        signed_in: Option<bool>,
        models: Vec<ModelInfo>,
        /// This model's efforts were reported even when the list is empty.
        selected: Option<String>,
    },
    /// A resumed talk can tell the choices of one model, but cannot say which is the default for a new talk.
    Efforts {
        model: String,
        efforts: Vec<String>,
    },
    /// What its program calls the talk, by itself or because it was asked. At any time. Empty: it was asked and has none.
    Named(String),
    /// Its program said how it works. True: it was told to work without asking, and somebody else, such as an organisation,
    /// does not let it. Never told: its program does not say.
    Forbidden(bool),
    /// What the person has to know of how it works here, in one line.
    Note(String),
    /// What the person could say next, a moment after the end of a turn. Not after each one.
    Offers(String),
    /// So many commands and helpers run on when the turn is over. Told when it changes. They end with the program.
    Left(usize, Vec<String>),
    /// Whether all of these are servers, which wait at a port and never end by themselves. Found out here, a moment after
    /// the end of the turn, and told when it changes. Never told: nobody knows.
    Serves(bool),
    /// The turn is over. Every `Say` gets exactly one with its key, also when the program dies (then `Gone` follows).
    /// Without a `Began` before it the prompt was not taken, or nobody knows. Every turn of its own gets one without a
    /// key, and always before the next `Began` or the end of a prompt.
    Ended(Option<String>, Why),
    /// The program is gone. Nothing follows.
    Gone(Why),
}

/// Local choice when the agent acknowledged Stop but cleanup was not confirmed.
pub const END_PROGRAM: &str = "nova/end-program";

/// A question whose key begins so asks whether an address may be opened, and its program does not open it. Nova does with a yes.
pub const OPENS: &str = "nova/opens/";
