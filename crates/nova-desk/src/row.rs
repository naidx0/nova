//! What a row of a thread says, ready to show. Made when it is drawn; long words are lent, not copied.

use std::borrow::Cow;

use crate::{
    View,
    chat::{Chat, File, Made, Part, RowId, State, read_picture, was_stopped},
    hops::Talk,
    words,
};
use nova_model::{
    Answer, Ask, AskId, AskKind, AskState, Body, CallState, Changes, Choice, Ended, Item, Ms, Pick, Plan, Said, Sent,
    StepState, ThingId, Tool, Wants, What, Who, brain::BACK, clip, rooms::Shared,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Row<'a> {
    pub id: RowId,
    /// Another number whenever the row looks different.
    pub version: u32,
    /// How deep it stands in a turn that is over and was opened: its chapters at 1. Everything else at 0.
    pub inside: u8,
    /// Its turn is over and was opened. What failed counts then: while it works it mostly goes on another way. A row of
    /// messages says so also when the turn is shut.
    pub over: bool,
    /// It stands under what its agent said before it began.
    pub headed: bool,
    /// Something that it stands for failed, and nothing in its turn put that right. Also while the turn goes on.
    pub wrong: bool,
    pub is: Is<'a>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Is<'a> {
    Said(Message<'a>),
    /// What the agent says, as Markdown. `live` while more is coming.
    Words {
        text: &'a str,
        live: bool,
    },
    Work(Line<'a>),
    /// What agents said to each other in one turn, a line for each other session that stands here. Open it has all of it.
    Passed {
        all: Vec<Talk<'a>>,
        open: bool,
    },
    /// Those that one turn put on some work, as `Desk::job` tells. A press opens it.
    /// `away`: its steps are put away, and once nobody waits for anything there this goes with them.
    Job {
        away: bool,
        open: bool,
    },
    /// What a turn did before its last words, in one line. A press opens it: all of that follows as rows of its own.
    Fold {
        took: Ms,
        /// "Read 6 files, changed 2".
        about: &'a str,
        /// What failed in it and nothing put right: "1 failed", or nothing.
        failed: &'a str,
        open: bool,
    },
    /// Steps that stand together, in one line: how many, one of each kind for its sign, and "Read 6 files, changed 2 files".
    /// A press opens it: their kinds follow as rows of their own, and what goes on now or failed does so in any case.
    Rest {
        steps: usize,
        kinds: Vec<Line<'a>>,
        /// The pictures that were read in them, oldest first.
        reads: Vec<Shot<'a>>,
        about: &'a str,
        open: bool,
    },
    /// A step of the turn that goes on, and the picture that it read.
    Live {
        it: &'a crate::deeds::Now,
        reads: Vec<Shot<'a>>,
    },
    /// What it said before it began, over what it does then, as Markdown. A press puts all of that away, and brings it back.
    Head {
        says: &'a str,
        /// It is at it.
        works: bool,
        /// Something in it failed, and nothing put that right yet.
        wrong: bool,
        /// "46 passed", "6 files read". Empty where the lines say more, or nothing does.
        figure: &'a str,
        changes: Option<Changes>,
        open: bool,
    },
    /// What it did next, by the agent's own words for it. A press opens it: its steps follow as rows of their own.
    Chapter {
        name: &'a str,
        /// Something in it failed and was never put right.
        wrong: bool,
        /// The keys of the signs of the services it used, while it is shut.
        services: &'a [&'static str],
        /// "1 failed", "14 passed" or "9 steps". Empty where the lines say more.
        figure: &'a str,
        changes: Option<Changes>,
        open: bool,
    },
    /// What it thought, all of it. `live`: more of it comes.
    Thinks {
        text: Cow<'a, str>,
        open: bool,
        live: bool,
    },
    /// What it did with a service: the key of its sign, empty when Nova has none, its name, what it was about and one figure.
    Service {
        key: &'static str,
        name: &'a str,
        says: &'a str,
        figure: &'a str,
        reads: Vec<Shot<'a>>,
        open: bool,
    },
    /// The lines of a file that it changed, each with its sign.
    Change {
        path: &'a str,
        out: &'a str,
        changes: Changes,
        open: bool,
    },
    /// All else in words, and what came of it. A press shows its steps in one block.
    Quiet {
        says: &'a str,
        figure: &'a str,
        wrong: bool,
        reads: Vec<Shot<'a>>,
        open: bool,
    },
    /// The pages behind an answer, under its last line. Shut it has no room. `rest`: whether it also shows what is no page.
    Read {
        read: &'a nova_model::sources::Read,
        open: bool,
        rest: bool,
    },
    /// What came out of a turn to be looked at, each by its address.
    Made(Cow<'a, Ended>),
    /// The pictures that its agent looked at last, oldest first, while its steps are put away.
    Saw(Vec<Shot<'a>>),
    /// Thin cards under a turn that is over.
    Files(&'a [File]),
    /// The whole plan is the page beside the thread.
    Plan {
        plan: &'a Plan,
        count: String,
    },
    Ask(Question<'a>),
    /// Something that was put into the room.
    Shared(&'a Shared),
    /// From here on it is this one that speaks. `Desk::speaker` has its name.
    Speaks(&'a Pick),
    /// A quiet line of Nova's own: how a turn ended when it did not simply end well, or what else there is to know.
    End(String),
    /// A turn is over and did not come to its end by itself: how it ended, and why where that says more.
    Over(Close, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reads {
    /// It is on its way there, or waits and was never handed over. Nobody has said yet whether it can go in.
    Comes,
    /// It is in the turn that runs.
    There,
    /// The turn that runs did not take it.
    Later,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message<'a> {
    pub by: &'a Who,
    /// The question that it answers, unless that stands right above it.
    pub asked: Option<&'a str>,
    pub text: &'a str,
    /// Where it answers several questions at once, after a break: each of them, and what the person said to it. They are in
    /// `text` too, as they are sent.
    pub each: Vec<(&'a str, &'a str)>,
    /// "To Till": only its session hears it, which hands it on. Then it is a line between agents.
    pub to: Option<(String, Option<String>)>,
    pub files: &'a [String],
    /// Who is to answer it, while it waits.
    pub waits_for: Option<&'a Pick>,
    /// How it gets to the agent, while that has not read it.
    pub reads: Option<Reads>,
    /// What stands under it, quietly. Nothing when it simply arrived.
    pub note: Option<String>,
    /// "Send again" stands beside the note.
    pub again: bool,
    /// "Take back" does.
    pub back: bool,
    /// "Send now" does: it waits for what runs.
    pub now: bool,
    /// All of a long one is seen.
    pub open: bool,
    /// Nova wrote it and not the person: a quiet line, and how often the same step of a plan was tried here before.
    pub by_nova: Option<u32>,
}

impl Message<'_> {
    /// All its words. Of several answers each stands under its question.
    pub fn says(&self) -> Cow<'_, str> {
        if self.each.is_empty() {
            return self.text.into();
        }
        self.each.iter().map(|(asked, says)| format!("{asked}\n{says}")).collect::<Vec<_>>().join("\n\n").into()
    }

    /// What the person typed of it.
    pub fn own(&self) -> Cow<'_, str> {
        if self.each.is_empty() {
            return self.text.into();
        }
        self.each.iter().map(|it| it.1).collect::<Vec<_>>().join("\n\n").into()
    }

    /// What `back` is called. The words of an agent do not come back to the person: they are only not said.
    pub fn back_says(&self) -> &'static str {
        if matches!(self.by, Who::Agent(_)) { words::CANCEL } else { words::TAKE_BACK }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line<'a> {
    /// With what. Nothing for a thought and for what it did with Nova's own tools.
    pub tool: Option<&'a Tool>,
    /// Which of those that was.
    pub did: Option<What>,
    pub verb: &'a str,
    /// Short enough for a line: a file's own name, the first line of a command.
    pub thing: String,
    pub whole: &'a str,
    pub result: &'a str,
    /// What came out of it: what a command said, the lines of a change, or what it thought.
    pub out: Cow<'a, str>,
    /// The end of what a command said that failed, in a turn that is over.
    pub last: Vec<String>,
    /// How often, when that is more than once before it said something. The rest is from the last time.
    pub times: usize,
    pub changes: Option<Changes>,
    pub took: Option<String>,
    /// It runs now.
    pub live: bool,
    /// What went wrong, in a word.
    pub wrong: Option<&'static str>,
    /// A press goes to this thread, page or terminal, or to the plan of this thread.
    pub to: Option<View>,
    /// It shows what it did.
    pub open: bool,
    /// What it thought, and not what it did.
    pub thought: bool,
    /// It looks at a page or a program: whether its picture is still to come, and whether that is what it has in front of it.
    pub looks: Option<[bool; 2]>,
    /// Pictures of what it looked at, oldest first: each with its file, what the step did there and what that is called.
    pub pictures: Vec<(&'a str, &'a str, String)>,
    /// The pictures that it read, oldest first: the same file twice when it was read twice.
    pub reads: Vec<Shot<'a>>,
    /// They stand at the line that this one is under.
    pub shown: bool,
    /// The setting or routine that it changed, or proposes to.
    pub set: Option<&'a nova_model::tools::Set>,
    /// What it did on a drawing: a press shows it there.
    pub drew: Option<&'a nova_model::tools::Drew>,
    /// It sorted something in the Inbox: whether that was taken back, and until then the number that does it.
    pub sorted: Option<(bool, Option<i64>)>,
    /// A press leads there, in the words of a `Lead`.
    pub leads: Option<&'a str>,
    /// It was in this window of another program. A press shows it where it is.
    pub lent: Option<nova_model::LentId>,
    /// One had to sign in where it was. That is done on the computer that has the page.
    pub signs: bool,
}

/// A picture that an agent saw, as it was then.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot<'a> {
    /// The step in which it did.
    pub item: nova_model::ItemId,
    /// The copy that was kept, on the computer of its agent.
    pub kept: &'a str,
    /// The file that it read. Empty: a tool gave the picture, or it is of a page.
    pub path: &'a str,
    /// What gave it then.
    pub name: String,
}

/// The one that belongs to the line of its step.
pub(crate) fn shot(item: &Item) -> Option<Shot<'_>> {
    seen(item).filter(|_| read_picture(item).is_some())
}

pub(crate) fn seen(item: &Item) -> Option<Shot<'_>> {
    match &item.body {
        Body::Call(call) => {
            let (kept, reads) = (call.picture.as_deref()?, call.tool == Tool::Read);
            let name = if reads { String::new() } else { words::short(&call.tool, &call.target) };
            Some(Shot { item: item.id, kept, path: if reads { &call.target } else { "" }, name })
        }
        Body::Did(did) => {
            let kept = did.picture.as_deref().filter(|it| did.no.is_none() && !it.is_empty())?;
            Some(Shot { item: item.id, kept, path: "", name: words::named(did) })
        }
        _ => None,
    }
}

impl<'a> Line<'a> {
    /// The memory of the agent was compacted here.
    pub fn is_compacted(&self) -> bool {
        self.verb == words::COMPACTED
    }

    /// All of it is in the line, so a press has nothing to open. Of a command it is worth a word that nothing came out.
    pub fn is_bare(&self) -> bool {
        let more = || {
            let about = self.whole.trim();
            !about.is_empty() && about != self.thing
                || self.to.is_some()
                || self.leads.is_some()
                || self.set.is_some()
                || self.looks.is_some()
        };
        self.sorted.is_some()
            || self.out.trim().is_empty()
                && (self.thought || self.is_compacted() || self.did.is_some() && !self.live && !more())
    }

    /// What came of it, in a word or two. "2 failed" and "exit 1" say that it failed, and more. One with a key is not said.
    pub fn came(&self) -> Option<&'a str> {
        let says = Some(self.result.trim()).filter(|it| self.changes.is_none() && !it.is_empty() && !it.contains('\n'));
        let says = says.filter(|it| it.starts_with(&nova_model::shown_line(it)));
        says.filter(|it| it.contains(words::FAILED) || self.wrong.is_some() && it.starts_with("exit "))
            .or(self.wrong)
            .or(says)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question<'a> {
    pub id: AskId,
    pub text: &'a str,
    pub why: &'a str,
    /// What it wants to do, when it asks for leave.
    pub wants: Option<Line<'a>>,
    /// An answer gives a right, also where it is one of several choices, as for a sign-in.
    pub allows: bool,
    /// What a yes for more than this once is called, when it can be given.
    pub always: Option<&'static str>,
    pub choices: &'a [Choice],
    pub many: bool,
    pub free: bool,
    /// It wants the person's own mouse or turn: its reason says in which window and on which computer.
    pub needs: bool,
    /// It wants to use a window of the computer, called about so.
    pub window: Option<&'a str>,
    /// A yes opens the list of sessions that other programs began, with the reason in the search.
    pub sessions: bool,
    /// What Nova would answer, and why.
    pub would: Option<&'a nova_model::Would>,
    /// It can be answered now.
    pub open: bool,
    /// The answer that was given and heard, in words.
    pub answer: Option<String>,
    /// What the person answered and its computer has not heard yet.
    pub yours: Option<String>,
    /// That computer is away: when the answer goes out.
    pub note: Option<String>,
}

impl Question<'_> {
    /// What one reads as the answer. Nobody waits for a computer to see what they chose.
    pub fn says(&self) -> &str {
        self.answer.as_deref().or(self.yours.as_deref()).unwrap_or("Not answered")
    }

    /// The button that these words are, when it asks for leave: a yes, a no, or what the button itself says. None: they say
    /// more than that, or it has answers of its own. Whoever shows a box must know that the words were begun for this one.
    pub fn means(&self, text: &str) -> Option<Answer> {
        self.wants.as_ref()?;
        let text = text.trim().to_lowercase().replace('\u{2019}', "'");
        if self.always.is_some_and(|it| it.to_lowercase() == text || words::always_before(it) == Some(&text)) {
            return Some(Answer::AllowAlways);
        }
        let said: Vec<_> = text.split([' ', '\n', ',', '.', '!']).filter(|it| !it.is_empty()).collect();
        if words::NO.contains(&&*said.join(" ")) {
            return Some(Answer::Deny);
        }
        // "do not" begins so, and Enter comes too early at times.
        let yes = said != ["do"]
            && said.iter().any(|it| words::YES.contains(it))
            && said.iter().all(|it| words::YES.contains(it) || words::WITH_YES.contains(it));
        yes.then_some(Answer::Allow)
    }
}

/// How a turn ended. Each has a sign of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum End {
    Done,
    /// It says that it is done, and the last run of the tests says that it is not.
    Wrong,
    Stopped,
    Failed,
    Limit,
}

/// "Done in 18 s", and what the last run of the tests in it said: "48 tests passed".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Close {
    pub is: End,
    pub says: String,
    pub tests: String,
}

/// What is told of an answer when somebody points at it.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub at: Ms,
    pub took: Ms,
    /// How many tokens it wrote, and how many it read for the first time.
    pub wrote: Option<u64>,
    pub read: Option<u64>,
    pub model: Option<String>,
    /// Of the last turn that is over.
    pub newest: bool,
    /// How it ended, when it was work. A plain answer has no sign, and one that broke off has a row of its own.
    pub end: Option<Close>,
    /// Either of these two says how long it took.
    pub says_took: bool,
}

fn wants<'a>(tool: &'a Tool, target: &'a str) -> Line<'a> {
    Line {
        tool: Some(tool),
        verb: words::verb(tool, CallState::Running),
        // Who is asked for leave sees what it is for.
        thing: if *tool == Tool::Search { target.into() } else { words::short(tool, target) },
        whole: target,
        ..Line::default()
    }
}

/// What the engine told the agent of this thread, for the agent: `49f265 "Its name" is done. It says: ...`, or what is
/// still open. All of it is there when it is opened.
fn heard(text: &str) -> Line<'_> {
    let first = words::of_note(text.lines().next().unwrap_or_default());
    let named = first.split_once('"').and_then(|(_, rest)| rest.rsplit_once("\" "));
    let (verb, name, how) = match named {
        Some((name, how)) => (words::HEARD, name, how.split_once(". ").map_or(how, |it| it.0).trim_end_matches('.')),
        None => first.split_once(": ").map_or(("", first, ""), |(verb, rest)| (verb, rest, "")),
    };
    Line { verb, thing: clip(name, 80), whole: name, result: how, out: text.into(), ..Line::default() }
}

/// The time, and how far the clock on the wall is ahead of it.
#[derive(Clone, Copy)]
pub(crate) struct Wall {
    pub now: Ms,
    pub ahead: Ms,
}

/// `sending`: an act of the person about this item has no answer yet.
/// `me`: the thread it is in.
fn is(item: &Item, me: ThingId, sending: bool, wall: Wall) -> Is<'_> {
    match &item.body {
        Body::Said(Said { by, text, .. }) if *by == Who::Agent(me) => Is::Work(heard(text)),
        Body::Said(Said { by, text, files, sent, pick, left_out, .. }) => {
            let each = if matches!(by, Who::Agent(_)) { vec![] } else { words::answers_each(text) };
            let (asked, text) = words::answers(text).map_or((None, &**text), |(asked, text)| (Some(asked), text));
            let (to, text) = nova_model::to_helpers(text)
                .filter(|_| !matches!(by, Who::Agent(_)))
                .map_or((None, text), |(names, text)| (Some(words::to(&names)), text));
            let by_nova = nova_model::tools::by_nova(files);
            // To the agent it is an order, and to who reads along it is what happened.
            let text = if by_nova.is_some() && text == nova_model::GO_ON { words::WENT_ON } else { text };
            Is::Said(Message {
                by,
                by_nova,
                asked: asked.filter(|_| each.is_empty()),
                text,
                each,
                // There they only say whom it is for.
                files: if to.is_some() || by_nova.is_some() { &[] } else { files },
                to,
                waits_for: pick.as_ref().filter(|_| *sent == Sent::Waiting && !sending),
                reads: match sent {
                    Sent::Starting if item.stands.is_some() => Some(Reads::There),
                    Sent::Waiting if item.run.is_none() && item.stands.is_none() => Some(Reads::Comes),
                    Sent::Waiting => Some(Reads::Later),
                    _ => None,
                },
                note: left_out.then_some(words::LEFT_OUT).or(words::sent(*sent)).map(Into::into),
                again: matches!(sent, Sent::Unsure | Sent::NotSent) && !sending,
                back: *sent == Sent::Waiting && !sending,
                now: *sent == Sent::Waiting && !sending && !matches!(by, Who::Agent(_)),
                open: false,
            })
        }
        Body::Words { text, done } => Is::Words { text, live: !done },
        Body::Thought { text, took } => {
            let (about, out) = crate::story::thought(text);
            Is::Work(Line {
                verb: if about.is_some() { "" } else { words::THOUGHT },
                thing: about.unwrap_or_default(),
                out: out.into(),
                live: took.is_none(),
                thought: true,
                ..Line::default()
            })
        }
        Body::Call(call) => Is::Work(Line {
            result: if call.state == CallState::CutOff && !was_stopped(call) && !call.is_by_the_clock() {
                words::CUT_OFF
            } else if call.is_in_nova()
                || call.changes.is_some() && words::lines_of(call).is_none()
                || call.result == WELL
            {
                ""
            } else {
                words::of_note(call.own_result())
            },
            out: (&*call.out).into(),
            // What it is for has its verb in it.
            verb: if words::purpose(call).is_some() {
                ""
            } else if call.result == nova_model::NEW_FILE {
                "Created"
            } else if call.is_in_nova() {
                words::KEPT
            } else {
                words::verb_of(call)
            },
            changes: words::lines_of(call),
            live: call.state == CallState::Running,
            wrong: match call.state {
                CallState::Failed => Some(words::FAILED),
                // Its turn says why, and nothing went wrong with it.
                CallState::CutOff | CallState::Running | CallState::Done | CallState::Refused => None,
            },
            to: call.helper.map(View::Thing),
            thing: words::purpose(call).map_or_else(|| words::short(&call.tool, &call.target), Into::into),
            ..wants(&call.tool, &call.target)
        }),
        Body::Did(did) => Is::Work(Line {
            did: Some(did.what),
            verb: words::deed(did),
            thing: words::named(did),
            whole: &did.name,
            out: did.no.as_deref().filter(|_| !did.found_nothing()).unwrap_or_default().into(),
            wrong: words::why(did).filter(|_| !words::missed(did)),
            set: did.set.as_ref(),
            drew: did.drew.as_ref(),
            leads: did.leads.as_deref().filter(|_| did.lent().is_none()),
            lent: did.lent(),
            signs: did.sign_in == Some(true),
            result: words::became(did),
            sorted: did.sorted.map(|it| (it.back, Some(it.batch).filter(|_| !it.back && item.at > wall.now - BACK))),
            to: did.thing.filter(|_| did.what != What::Removed).map(if did.what == What::Plan {
                View::Plan
            } else {
                View::Thing
            }),
            ..Line::default()
        }),
        Body::Plan(plan) => {
            let steps = || plan.phases.iter().flat_map(|p| &p.steps);
            let done = steps().filter(|s| s.state == StepState::Done).count();
            Is::Plan { plan, count: words::plan(done, steps().count()) }
        }
        Body::Ask(ask) => Is::Ask(question(ask, sending)),
        Body::Ended(ended) => Is::End(words::end(&ended.why, wall.now, wall.ahead).unwrap_or_default()),
        Body::Note(text) => Is::End(words::of_note(text).into()),
        Body::Compacted(it) => Is::Work(Line {
            verb: words::COMPACTED,
            thing: words::compacted(it),
            out: (&*it.says).into(),
            ..Line::default()
        }),
        Body::Shared(it) => Is::Shared(it),
        Body::Speaks(who) => Is::Speaks(who),
        Body::Showed(it) => {
            Is::Made(Cow::Owned(Ended { made: it.urls.clone(), sites: it.sites.clone(), ..Ended::default() }))
        }
        Body::Unknown(_) => Is::End(words::NEWER_ITEM.into()),
    }
}

/// What several times came to: how long they took, what they changed and, when somebody looks, all that came out of them.
fn together<'a>(line: &mut Line<'a>, all: &[&'a Item]) {
    let (mut took, mut out) = (0, vec![]);
    line.changes = None;
    for item in all {
        if let Body::Did(did) = &item.body
            && let Some(path) = did.picture.as_deref().filter(|_| did.no.is_none())
        {
            line.looks = Some([path.is_empty(), false]);
            if path.is_empty() {
                continue;
            }
            line.pictures.push((path, did.verb(), words::named(did)));
        }
        let (long, said) = match &item.body {
            Body::Call(call) => {
                line.reads.extend(shot(item));
                if let Some(path) = call.picture.as_ref().filter(|_| call.tool.is_outside()) {
                    line.looks = Some([false, false]);
                    line.pictures.push((
                        path,
                        words::verb(&call.tool, call.state),
                        words::short(&call.tool, &call.target),
                    ));
                }
                let sum = |a: Changes, b: Changes| {
                    let (added, removed) = (a.added + b.added, a.removed + b.removed);
                    Changes { added, removed, ..a }
                };
                line.changes = line.changes.into_iter().chain(words::lines_of(call)).reduce(sum);
                (call.took, &call.out)
            }
            Body::Thought { text, took } => (*took, text),
            _ => continue,
        };
        took += long.unwrap_or(0);
        out.push(&**said);
    }
    line.took = words::took(took);
    if line.thought {
        // Its name is in the line, so of one alone only the rest stands under it.
        if line.open && all.len() > 1 {
            line.out = out.iter().map(|it| it.trim()).collect::<Vec<_>>().join("\n\n").into();
        }
        return;
    }
    if line.open && all.len() > 1 {
        line.out = out.join("\n").into();
    }
    if line.pictures.is_empty() {
        line.times = all.len();
    }
}

/// Some programs say this of a command that went well. That it did its place says.
const WELL: &str = "exit 0";

/// So many lines of a command that failed say why.
const LAST: usize = 3;

/// A step of a turn that went well and is over.
fn in_story<'a>(line: &mut Line<'a>, item: &'a Item, over: bool) {
    if over {
        // None of them is the one in front of it now.
        line.looks = None;
    }
    match &item.body {
        // Its program did not say how it ended. The turn did not wait for more.
        Body::Call(call)
            if over && call.state == CallState::CutOff && call.tool != Tool::Agent && !call.is_by_the_clock() =>
        {
            (line.result, line.verb) = ("", words::verb(&call.tool, CallState::Done));
        }
        Body::Call(call) if crate::story::failed(item) => {
            line.wrong = line.wrong.or(Some(words::FAILED));
            if over && call.tool == Tool::Run && !line.open {
                // What its line says already is not said again.
                let says = |it: &&str| !it.trim().is_empty() && it.trim() != line.result.trim();
                let mut last: Vec<_> = call.out.lines().rev().map(str::trim_end).filter(says).take(LAST).collect();
                last.reverse();
                line.last = nova_model::shown_lines(&call.out, last);
            }
        }
        _ => {}
    }
}

/// The answer that was given, in words. `allows`: it was about something the agent wants to do. A no to any other question
/// forbids nothing, it is one that nobody answered.
pub(crate) fn chose(answer: &Answer, choices: &[Choice], always: Option<&str>, allows: bool) -> String {
    let twice = |c: &Choice| choices.iter().any(|other| other.label == c.label && other.note != c.note);
    let label = |c: &Choice| match &*c.note {
        note if !note.is_empty() && twice(c) => format!("{} ({note})", c.label),
        _ => c.label.clone(),
    };
    match answer {
        Answer::Allow => "Allowed".into(),
        Answer::AllowAlways if always == Some(words::ALLOW_THEIRS) => "Always allowed, by the agent's own rules".into(),
        Answer::AllowAlways if always == Some(words::ALLOW_LASTING) => "Always allowed, in every session".into(),
        Answer::AllowAlways => "Always allowed here".into(),
        Answer::Deny if allows => words::NOT_ALLOWED.into(),
        Answer::Deny => words::SKIPPED.into(),
        Answer::Picked(all) => {
            all.iter().filter_map(|n| choices.get(*n as usize)).map(label).collect::<Vec<_>>().join(", ")
        }
        Answer::Words(words) => words.clone(),
    }
}

pub(crate) fn question(ask: &Ask, sending: bool) -> Question<'_> {
    let (wants, always, choices, many, free) = match &ask.kind {
        AskKind::Permission { tool, target, always } => {
            let theirs = ask.wants == Wants::Title || !tool.can_hold(target);
            let says = match () {
                () if theirs => words::ALLOW_THEIRS,
                () if ask.wants == Wants::Outside => words::ALLOW_LASTING,
                () => words::ALLOW_ALWAYS,
            };
            (Some(wants(tool, target)), always.then_some(says), &[][..], false, false)
        }
        AskKind::Choice { options, many, free } => (None, None, &options[..], *many, *free),
    };
    let answer = match &ask.state {
        AskState::Answered(answer) => Some(chose(answer, choices, always, wants.is_some())),
        AskState::Open | AskState::Over => None,
    };
    Question {
        id: ask.id,
        text: &ask.text,
        why: &ask.why,
        wants,
        allows: !ask.is_for_a_room(),
        always,
        choices,
        many,
        free,
        needs: ask.needs.is_some(),
        window: ask.window.as_deref(),
        sessions: ask.wants == Wants::Sessions,
        would: ask.would.as_ref(),
        open: ask.state == AskState::Open && !sending,
        answer,
        yours: None,
        note: None,
    }
}

impl Chat {
    /// Looks with one name have the time behind it, from the beginning of their turn.
    fn tell_apart(line: &mut Line, all: &[&Item], since: Ms) {
        let names: Vec<_> = line.pictures.iter().map(|it| it.2.clone()).collect();
        let seen = all.iter().filter(|i| crate::chat::has_picture(i));
        for ((_, _, name), item) in line.pictures.iter_mut().zip(seen) {
            if names.iter().filter(|it| *it == name).count() > 1 {
                *name = format!("{name}, {}", words::counts(item.at - since));
            }
        }
    }

    /// Of the steps at these places only what their signs need. What they say may change without this line.
    fn signs(&self, kinds: &[u64], wall: Wall) -> Vec<Line<'_>> {
        let line = |n: &u64| match is(self.at(*n)?, self.thing, false, wall) {
            Is::Work(Line { tool, did, to, looks, whole, .. }) => {
                // What is not there has the sign of what its words lead to.
                let whole = if did.is_some() && to.is_none() { whole } else { "" };
                Some(Line { tool, did, to, looks, whole, ..Line::default() })
            }
            _ => None,
        };
        kinds.iter().filter_map(line).collect()
    }

    fn shots(&self, places: &[u64]) -> Vec<Shot<'_>> {
        places.iter().filter_map(|n| shot(self.at(*n)?)).collect()
    }

    /// `sending` says whether an act about this item has no answer yet.
    pub(crate) fn row(&self, at: usize, sending: impl Fn(&Item) -> bool, wall: Wall) -> Option<Row<'_>> {
        let (slot, item, typed) = self.slot_item(at)?;
        let (mut all, mut began) = (vec![item], None);
        let mut is = match self.made(slot.id) {
            Some(Made::Fold { took, about, failed, open }) => Is::Fold { took: *took, about, failed, open: *open },
            Some(Made::Rest { steps, kinds, reads, about, open }) => {
                // Open it leaves them to the lines under it.
                let reads = if *open { vec![] } else { self.shots(reads) };
                Is::Rest { steps: *steps, kinds: self.signs(kinds, wall), reads, about, open: *open }
            }
            Some(Made::Live(it)) => Is::Live { it, reads: shot(item).into_iter().collect() },
            Some(Made::Saw(all)) => Is::Saw(all.iter().filter_map(|n| seen(self.at(*n)?)).collect()),
            Some(Made::Files(files, _)) => Is::Files(files),
            Some(Made::Chapter { name, wrong, services, figure, changes, open }) => {
                Is::Chapter { name, wrong: *wrong, services, figure, changes: *changes, open: *open }
            }
            Some(Made::Job { away, open, .. }) => Is::Job { away: *away, open: *open },
            Some(Made::Head { says, works, wrong, figure, changes, open }) => {
                Is::Head { says, works: *works, wrong: *wrong, figure, changes: *changes, open: *open }
            }
            Some(Made::Before(cut)) => match &item.body {
                Body::Words { text, .. } => Is::Words { text: text[..*cut].trim_end(), live: false },
                _ => is(item, self.thing, false, wall),
            },
            Some(Made::Says(text)) => Is::Words { text, live: false },
            Some(Made::Thinks { text, open }) => Is::Thinks { text: text.into(), open: *open, live: false },
            Some(Made::Thought { open, live }) => {
                let text = crate::story::without_holes(crate::story::words_in(item)).into();
                Is::Thinks { text, open: *open, live: *live }
            }
            Some(Made::Service { key, name, says, figure, reads, open }) => {
                Is::Service { key, name, says, figure, reads: self.shots(reads), open: *open }
            }
            Some(Made::Change { path, out, changes, open, .. }) => {
                Is::Change { path, out, changes: *changes, open: *open }
            }
            Some(Made::Quiet { says, figure, wrong, reads, open }) => {
                Is::Quiet { says, figure, wrong: *wrong, reads: self.shots(reads), open: *open }
            }
            Some(Made::Again(places, since)) => {
                began = *since;
                all = places.iter().filter_map(|n| self.at(*n)).collect();
                let newest = all.iter().rev().find(|i| crate::chat::has_picture(i)).or(all.last())?;
                is(newest, self.thing, false, wall)
            }
            Some(Made::Ends(end, worked)) => {
                let Body::Ended(ended) = &item.body else { return None };
                let why =
                    words::end(&ended.why, wall.now, wall.ahead).or_else(|| ended.gave_up.clone()).unwrap_or_default();
                match end.clone() {
                    Some(end) if end.is == End::Stopped && !worked => Is::End(end.says),
                    Some(end) => Is::Over(end, why),
                    None => Is::Over(Close { is: End::Limit, says: why, tests: String::new() }, String::new()),
                }
            }
            None => match &item.body {
                Body::Ended(ended) if slot.id.part == Part::Made => Is::Made(Cow::Borrowed(ended)),
                Body::Ended(ended) if slot.id.part == Part::Read => {
                    let rest = self.is_open(RowId { part: Part::Unread, ..slot.id });
                    Is::Read { read: crate::chat::read_for(ended)?, open: self.is_open(slot.id), rest }
                }
                _ => {
                    let talks = self.talks_at(item, self.is_open(slot.id));
                    talks.unwrap_or_else(|| is(item, self.thing, sending(item), wall))
                }
            },
        };
        let over = (slot.inside > 0 || matches!(is, Is::Passed { .. })) && self.away(item.n).is_some();
        let wrong = all.iter().any(|i| self.wrong.contains(&i.id));
        match &mut is {
            Is::Work(line) => {
                line.open = self.is_open(slot.id);
                line.shown = read_picture(item).is_some() && self.is_under(at);
                together(line, &all);
                line.changes = line.changes.filter(|it| !self.is_counted_below(item.n, *it));
                if slot.inside > 0 {
                    in_story(line, all.last().copied().unwrap_or(item), over);
                    began.into_iter().for_each(|since| Self::tell_apart(line, &all, since));
                }
                if let Some(looks) = &mut line.looks {
                    looks[1] = self.last_look().is_some_and(|it| all.iter().any(|i| i.id == it));
                }
            }
            Is::Ask(it) if it.answer.is_some() => {
                // The answer stands under it as a message, after Undo further down.
                if self.is_said_below(item.n, it.text) {
                    it.answer = Some(String::new());
                }
            }
            Is::Said(said) => {
                said.open = self.is_open(slot.id);
                if let Some(command) = self.holds.filter(|_| said.now).and_then(|id| self.item(id))
                    && let Body::Call(call) = &command.body
                {
                    said.note = Some(words::waits_behind(&words::short(&call.tool, &call.target)));
                }
                said.now &= typed.is_none() && self.goes != Some(item.id);
                let above =
                    at.checked_sub(1).and_then(|at| self.slot_item(at)).map(|(slot, it, _)| (slot.id.part, &it.body));
                said.asked = said
                    .asked
                    .filter(|asked| !matches!(above, Some((Part::Item, Body::Ask(ask))) if ask.text == *asked));
                if typed.is_some_and(|it| it.state != State::Going) {
                    said.reads = None;
                }
                (said.note, said.again, said.back) = match typed.map(|it| &it.state) {
                    Some(State::Comes) => (None, false, true),
                    Some(State::Away(computer)) => (Some(words::waits_for(computer)), false, true),
                    Some(State::Lost(computer, is)) => (Some(words::lost(computer, is)), false, false),
                    Some(State::Refused(why)) => (Some(words::not_sent(why)), true, true),
                    // Of one that goes out now a note would stand there for one picture and push what is under it down.
                    None if self.goes != Some(item.id) => (said.note.take(), said.again, said.back),
                    _ => (None, false, false),
                };
            }
            _ => {}
        }
        Some(Row { id: slot.id, version: slot.version, inside: slot.inside, over, headed: slot.headed, wrong, is })
    }
}
