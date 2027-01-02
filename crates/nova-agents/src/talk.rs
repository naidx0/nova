//! What is the same for every program: one turn at a time, every call and question closed, every `Say` with its end.
//! A driver only turns lines into events (`Speak`); it does no I/O and knows no clock.

use crate::{
    Event, Session, Start, Tell,
    process::{Process, Program, Tree, which},
    runs::{self, Ran},
    serves::Looks,
    straight::{Reads, Source, Straight},
    words::{self, Folder, Halves, list, may, plain},
};
use nova_model::health::Span;
use nova_model::{
    Answer, AskKind, Call, CallState, Choice, Compacted, Fill, ModelInfo, Ms, NOT_ENDED, Phase, Pick, Plan, Reason,
    Spent, Step, Tool, Wants, Why,
};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::{
    sync::mpsc,
    task::spawn_blocking,
    time::{Instant, sleep_until},
};

/// From the start of the program to its first answer.
const START: Duration = Duration::from_secs(60);
/// From `Stop` to the end of the turn. After that the program is ended; the talk can go on in a new one.
const STOP: Duration = Duration::from_millis(1500);
/// So long a program may think about a name for the talk.
const NAMES: Duration = Duration::from_secs(10);
/// What a command prints while it runs is told this often at most.
const PRINTS: Duration = Duration::from_millis(250);
/// How often it is looked whether a command still runs that was left running without a word of its program.
const LOOKS: Duration = Duration::from_secs(10);

/// What tells the agent to leave out another one has the key of that one behind this.
const LEAVE_OUT: &str = "leave-out:";
/// What Nova says into a turn by itself has a number behind this.
const NEWS: &str = "news:";

/// Words that the person did not write, so nobody waits to hear what became of them.
fn is_ours(key: &str) -> bool {
    [LEAVE_OUT, NEWS].iter().any(|it| key.starts_with(it))
}

pub(crate) trait Speak: Send + 'static {
    /// The program's name, for the person.
    fn label(&self) -> &str;
    fn open(&mut self, desk: &mut Desk);
    /// How a piece of words is found in a line of the program, where `hear` does nothing more for each one that goes on in the
    /// same stretch than `Desk::words` or `Desk::thought`. Nothing: its words never come in pieces.
    fn pieces(&self) -> Option<Reads> {
        None
    }
    fn hear(&mut self, line: Value, desk: &mut Desk);
    /// `Desk::prompt` is its key. What the program says about it ends in `Desk::ended` or `Desk::refused`.
    fn say(&mut self, text: String, files: Vec<PathBuf>, pick: Pick, desk: &mut Desk);
    /// Only while a turn runs. Ends in `Desk::steered`.
    fn steer(&mut self, key: String, text: String, files: Vec<PathBuf>, desk: &mut Desk);
    /// Its program gives back what its agent has not read. All others are told to leave it out.
    fn gives_back(&self) -> bool {
        false
    }
    /// This steer has no answer yet. Ends in `Desk::steered` too.
    fn take_back(&mut self, _key: &str, _desk: &mut Desk) {}
    /// To the helper of this call alone. Ends in `Desk::steered`.
    fn tell_helper(&mut self, key: String, _part: &str, _text: String, desk: &mut Desk) {
        desk.steered(&key, false);
    }
    /// Its memory is to become shorter. As with `say`, what comes of it ends in `Desk::ended` or `Desk::refused`.
    fn shorten(&mut self, desk: &mut Desk) {
        desk.refused(Why::Failed(format!("{} can't do that on request.", self.label())));
    }
    /// What to call a talk that begins with these words. It ends in `Desk::named`.
    fn name(&mut self, _text: &str, desk: &mut Desk) {
        desk.named("");
    }
    /// The time for that is up.
    fn unnamed(&mut self, _desk: &mut Desk) {}
    fn stop(&mut self, desk: &mut Desk);
    /// Only for one that goes on behind the turn. What comes of it ends in `Desk::call`, or in `Desk::still`. False: the
    /// program knows nothing of it, or cannot.
    fn stop_call(&mut self, _part: &str, _desk: &mut Desk) -> bool {
        false
    }
    /// Whether its session hears by itself that the person stopped one of its helpers. If not, Nova says it.
    fn hears_a_stop(&self) -> bool {
        true
    }
    fn refresh(&mut self, _desk: &mut Desk) {}
    /// What runs now is over when nothing comes for a while, so each piece of words has to come here.
    fn hears_each(&self, _desk: &Desk) -> bool {
        false
    }
    /// Of a call that its program is writing it does not know yet what it is about, so each piece of that has to come here.
    fn hears_what_is_given(&self) -> bool {
        false
    }
    /// In words for the person, where these complaints of its program have a known cause.
    fn why_it_ended(&self, _complaints: &str) -> Option<String> {
        None
    }
    /// It ended before it was ready, and this is why. True: with these words it can begin.
    fn begins_with(&self, _complaints: &str, _args: &mut [String]) -> bool {
        false
    }
    /// Only for an open question, once, and with an answer that fits it. `request` is what the program sent.
    fn answer(&mut self, request: Value, answer: Answer, desk: &mut Desk);
    /// No, and what to do in its place. Few programs take words with a no, so they come right behind it.
    fn instead(&mut self, request: Value, words: String, desk: &mut Desk) {
        self.answer(request, Answer::Deny, desk);
        desk.adds_news(words);
    }
    /// Every question that came at once has its answer. Only of one that asks so (`Desk::form`).
    fn filled(&mut self, _form: Form, _desk: &mut Desk) {}
}

/// What runs in the program, as far as it said so itself.
#[derive(Clone, Copy, Default, PartialEq)]
enum Turn {
    #[default]
    Idle,
    /// A turn that names no prompt of ours.
    Own,
    Prompt,
}

/// Where a driver puts what it has: lines for the program and events for the host.
#[derive(Default)]
pub(crate) struct Desk {
    pub folder: Folder,
    /// The name of the agent, for the person.
    label: String,
    /// Why the request failed that ends this turn, when its driver knows more of it than the words say.
    reason: Option<Reason>,
    out: Vec<Value>,
    events: Vec<Event>,
    turn: Turn,
    /// The key of the prompt that was handed over and has no end yet.
    prompt: Option<String>,
    /// How that one ends when the turn of its own before it is over: it never gets a turn.
    refused: Option<Why>,
    known: Option<(Option<String>, Option<String>)>,
    stopping: bool,
    gone: bool,
    deadline: Option<Instant>,
    pub refresh: Option<Instant>,
    calls: HashMap<String, (Call, Instant)>,
    printed: Option<Instant>,
    previews: HashMap<String, Call>,
    /// Commands whose turn ended with no word about them. They go on, and their program does not count them. Each with what
    /// the system runs for it, when that is certain.
    alone: HashMap<String, Option<Ran>>,
    /// Calls that were cut off with their turn. What they still print begins nothing.
    cut: HashSet<String>,
    /// Commands that the person ended in the middle of a turn. That is no failure of theirs.
    ended: HashSet<String>,
    /// Its processes, and which of them were there before the last prompt.
    tree: Option<(Arc<Tree>, Vec<u32>)>,
    /// What its program said last that runs on.
    left: (usize, Vec<String>),
    /// It was said that it makes its memory shorter.
    shortens: bool,
    /// The prompt that was handed over last asked for nothing else.
    told_to: bool,
    /// Its memory was compacted, and the next line of the talk has what it still knows.
    pub compacted: Option<Compacted>,
    /// The call that started the helper whose request is read now.
    pub asker: Option<String>,
    /// The next question is about another browser, and this is the address there. Empty: it does not say one.
    pub site: Option<crate::Away>,
    /// The open questions, each with what the program sent. One of a form has nothing of its own.
    asks: HashMap<String, (AskKind, Value)>,
    forms: Vec<Form>,
    steers: Vec<String>,
    /// Sending these again after a lost reply can deliver them twice.
    needs_receipt: HashSet<String>,
    /// What stands in them.
    texts: HashMap<String, String>,
    /// These the agent was told to leave out, and what became of them until it has read that.
    outs: HashMap<String, Option<bool>>,
    /// Helpers that the person stops, of which their session will not hear.
    stops: HashSet<String>,
    /// What Nova has to say into the turn, what goes with the next message, and how often it said something.
    news: Vec<String>,
    later: Vec<String>,
    said: u64,
    /// Kept here while nobody could read them.
    held: VecDeque<(String, String, Vec<PathBuf>)>,
    halves: Halves,
    marks: nova_model::marks::Marks,
    fill: Option<Fill>,
    forbidden: Option<bool>,
}

impl Desk {
    pub fn new(folder: Folder) -> Self {
        Self { folder, deadline: Some(Instant::now() + START), ..Self::default() }
    }

    #[cfg(test)]
    pub fn waits_for(&mut self, steer: &str) {
        self.steers.push(steer.into());
    }

    #[cfg(test)]
    pub fn told(&self) -> &[Event] {
        &self.events
    }

    #[cfg(test)]
    pub fn sent(&self) -> &[Value] {
        &self.out
    }

    pub fn send(&mut self, line: Value) {
        self.out.push(line);
    }

    /// Told again only when something is new.
    pub fn ready(&mut self, resume: Option<String>, model: Option<String>) {
        if self.known.is_none() {
            self.deadline = None;
        }
        let new = Some((resume.clone(), model.clone()));
        if self.known != new {
            self.known = new;
            self.events.push(Event::Ready { resume, model });
        }
    }

    /// A turn was asked for or runs.
    pub fn busy(&self) -> bool {
        self.running() || self.prompt.is_some()
    }

    pub fn running(&self) -> bool {
        self.turn != Turn::Idle
    }

    /// A turn that names no prompt of ours.
    pub fn own(&self) -> bool {
        self.turn == Turn::Own
    }

    pub fn prompt(&self) -> Option<&str> {
        self.prompt.as_deref()
    }

    /// The prompt was handed over and is not in the turn that runs, if one does.
    pub fn waits(&self) -> bool {
        self.prompt.is_some() && self.turn != Turn::Prompt
    }

    pub fn stopping(&self) -> bool {
        self.stopping
    }

    /// The program said that the prompt is in the turn that runs now. Only a driver can know this; words and calls
    /// alone are no proof.
    pub fn began(&mut self) {
        if self.waits() {
            self.own_ended(None, Why::Done);
            self.turn = Turn::Prompt;
            self.events.push(Event::Began(self.prompt.clone()));
        }
    }

    /// Something runs. While no prompt is known to be in it, it is a turn of its own.
    pub fn runs(&mut self) {
        if self.turn == Turn::Idle {
            self.turn = Turn::Own;
            self.events.push(Event::Began(None));
        }
    }

    // Flush the tail of a burst even when the command goes quiet.
    fn flush_previews(&mut self) {
        for (part, call) in self.previews.drain() {
            if let Some((old, _)) = self.calls.get_mut(&part)
                && *old != call
            {
                *old = call.clone();
                self.events.push(Event::Call { part, call });
            }
        }
        self.printed = None;
    }

    /// The last that was told are words, and with those that go on nothing has to be done here.
    fn goes_on_so(&self) -> bool {
        let words = matches!(self.events.last(), Some(Event::Words { .. } | Event::Thought { .. }));
        words && !self.stopping && !self.gone && !self.halves.waits() && !self.marks.waits()
    }

    pub fn words(&mut self, part: &str, more: &str) {
        if !more.is_empty() {
            self.flush_previews();
        }
        let more = self.marks.join(part, self.halves.join(part, more));
        if !more.is_empty() {
            self.runs();
            self.events.push(Event::Words { part: part.into(), more });
        }
    }

    pub fn thought(&mut self, part: &str, more: &str) {
        let more = self.halves.join(part, more);
        if !more.is_empty() {
            self.runs();
            self.events.push(Event::Thought { part: part.into(), more });
        }
    }

    pub fn says(&mut self, part: &str) {
        self.events.push(Event::Says(part.into()));
    }

    pub fn thinks(&mut self) {
        self.runs();
        self.events.push(Event::Thinks);
    }

    /// Before the turn began the message is still on its way. `wait` is in milliseconds, and nobody waits for longer than a day.
    pub fn again(&mut self, why: &str, wait: Option<f64>, nth: Option<(u64, u64)>) {
        if self.running() {
            let wait = wait.map_or(0, |ms| ms.clamp(0.0, 86_400_000.0) as Ms);
            let nth = nth.and_then(|(nth, of)| Some((nth.try_into().ok()?, of.try_into().ok()?)));
            self.events.push(Event::Again { why: why.into(), wait, nth });
        }
    }

    pub fn awaits_exit(&self, part: &str) -> bool {
        self.calls.get(part).is_some_and(|(old, _)| old.behind && (old.state == CallState::Running || old.exit_unknown))
    }

    /// Only an actual exit can correct a command that disappeared from the list.
    pub fn call(&mut self, part: &str, mut call: Call) {
        let old = self.calls.get(part);
        if old.is_some_and(|(old, _)| {
            old.state != CallState::Running && !(old.exit_unknown && call.report_exit.is_some())
        }) || old.is_none() && self.cut.contains(part)
        {
            return;
        }
        // Its turn is over, and with it what its program knew of it.
        if let Some((old, _)) = old.filter(|_| self.alone.contains_key(part)) {
            (call.tool, call.target) = (old.tool.clone(), old.target.clone());
        }
        call.behind |= old.is_some_and(|(old, _)| old.behind);
        // It did not go wrong: the person ended it.
        let over = call.state != CallState::Running;
        if self.stopping && call.state == CallState::Failed || over && self.ended.remove(part) {
            call.state = CallState::CutOff;
        }
        if over && self.stops.remove(part) && call.state == CallState::CutOff {
            self.news.push(words::helper_stopped(&call.target));
        }
        if !over && call.result.is_empty() && old.is_some_and(|(old, _)| old.result == NOT_ENDED) {
            call.result = NOT_ENDED.into();
        }
        let since = old.map_or_else(Instant::now, |(_, since)| *since);
        if call.state != CallState::Running && call.took.is_none() {
            call.took = Some(since.elapsed().as_millis() as i64);
        }
        let prints = call.state == CallState::Running
            && old.is_some_and(|(old, _)| {
                Call { out: call.out.clone(), inked: call.inked.clone(), ..old.clone() } == call
            });
        if prints && self.printed.is_some_and(|at| at.elapsed() < PRINTS) {
            self.previews.insert(part.into(), call);
            return;
        }
        self.previews.remove(part);
        if old.is_none_or(|(old, _)| *old != call) {
            if prints {
                self.printed = Some(Instant::now());
            }
            // One that ends behind the turn begins none.
            if !call.behind {
                self.runs();
            }
            self.calls.insert(part.into(), (call.clone(), since));
            self.events.push(Event::Call { part: part.into(), call });
            if over && self.alone.remove(part).is_some() {
                self.tell_left();
            }
        }
    }

    /// The turn does not wait for this call. Until its end is told it goes on, whatever became of the turn.
    pub fn behind(&mut self, part: &str) {
        if let Some(old) = self.going(part) {
            self.call(part, Call { behind: true, ..old });
        }
    }

    /// It was to end and does not: it is told once more, and says so.
    pub fn still(&mut self, part: &str) {
        self.ended.remove(part);
        self.stops.remove(part);
        let Some((call, _)) = self.calls.get_mut(part).filter(|(call, _)| call.state == CallState::Running) else {
            return;
        };
        call.result = NOT_ENDED.into();
        self.events.push(Event::Call { part: part.into(), call: call.clone() });
    }

    /// The commands that run and of which nobody says anything any more go on behind the turn, when the system has a
    /// process that can be one of them.
    fn leave_commands(&mut self) {
        let runs =
            |(call, _): &(Call, Instant)| call.tool == Tool::Run && call.state == CallState::Running && !call.behind;
        let all: Vec<_> = self.calls.iter().filter(|(_, it)| runs(it)).map(|(part, _)| part.clone()).collect();
        if all.is_empty() {
            return;
        }
        let there = self.tree.as_ref().and_then(|(tree, known)| runs::commands(tree, known)).unwrap_or_default();
        if there.is_empty() {
            return;
        }
        for part in &all {
            let mine = self.runs_for(part, &there).filter(|it| it.root.born != 0).cloned();
            self.behind(part);
            self.alone.insert(part.clone(), mine);
        }
        self.tell_left();
    }

    /// Which of these processes is this call, when that is certain.
    fn runs_for<'a>(&self, part: &str, all: &'a [Ran]) -> Option<&'a Ran> {
        let others = || {
            let rest = self.calls.iter().filter(|(of, (call, _))| *of != part && call.state == CallState::Running);
            rest.map(|(_, it)| &it.0)
        };
        // A helper runs commands of its own, and one that searches can be a process too.
        let known = others().all(|it| it.tool == Tool::Run).then(|| others().map(|it| &*it.target).collect::<Vec<_>>());
        which(all, &self.calls.get(part)?.0.target, known.as_deref())
    }

    /// Nothing comes of the turn that nobody asked for.
    fn let_go(&mut self) {
        if self.own() {
            self.leave_commands();
            self.own_ended(None, Why::Done);
        }
    }

    /// These are there. One whose process is known is over without it, and the others when nothing is there any more.
    fn alone_there(&mut self, all: &[Ran]) {
        let is_over = |mine: &mut Option<Ran>| match mine {
            Some(ran) => all.iter().find(|it| ran.goes_on_in(it)).map(|now| ran.clone_from(now)).is_none(),
            None => all.is_empty(),
        };
        let over = self.alone.iter_mut().filter_map(|(part, mine)| is_over(mine).then(|| part.clone()));
        for part in over.collect::<Vec<_>>() {
            if let Some(call) = self.going(&part) {
                // Its program says nothing of it, so nobody else can tell the session.
                self.call(&part, Call { state: CallState::CutOff, exit_unknown: true, ..call });
            }
        }
    }

    fn tell_left(&mut self) {
        let (count, mut names) = self.left.clone();
        names.extend(self.alone.keys().filter_map(|part| Some(self.calls.get(part)?.0.target.clone())));
        names.sort();
        self.events.push(Event::Left(count + self.alone.len(), names));
    }

    /// This call, as long as it has no end.
    pub fn going(&self, part: &str) -> Option<Call> {
        self.calls.get(part).map(|(call, _)| call).filter(|call| call.state == CallState::Running).cloned()
    }

    /// How long ago this call began.
    pub fn since(&self, part: &str) -> Option<Ms> {
        self.calls.get(part).map(|(_, since)| since.elapsed().as_millis() as Ms)
    }

    /// How long the turn has waited for this one.
    pub fn holds(&self, part: &str) -> Option<Duration> {
        let (call, since) = self.calls.get(part)?;
        (call.state == CallState::Running && !call.behind).then(|| since.elapsed())
    }

    /// A question is open: nothing that it is about runs yet.
    pub fn is_asking(&self) -> bool {
        !self.asks.is_empty()
    }

    /// Something runs that the turn waits for.
    pub fn held_up(&self) -> bool {
        self.calls.values().any(|(call, _)| call.state == CallState::Running && !call.behind)
    }

    pub fn helper(&mut self, part: &str, event: Event) {
        self.events.push(Event::Helper { part: part.into(), event: Box::new(event) });
    }

    pub fn tells(&mut self, helper: Option<String>, name: String, text: String, no: Option<String>) {
        self.runs();
        self.events.push(Event::Told { helper, name, text, no });
    }

    pub fn used(&mut self, spans: Vec<Span>, plan: &str) {
        self.events.push(Event::Used(spans, plan.into()));
    }

    /// Told only when it changed.
    pub fn forbidden(&mut self, is: bool) {
        if self.forbidden != Some(is) {
            self.forbidden = Some(is);
            self.events.push(Event::Forbidden(is));
        }
    }

    /// Told only when it changed.
    pub fn fill(&mut self, fill: Fill) {
        if self.fill != Some(fill) {
            self.fill = Some(fill);
            self.events.push(Event::Fill(fill));
        }
    }

    /// The same from a program that says only how much there is and how much of it is used.
    pub fn memory(&mut self, known: Option<(u64, u64)>) {
        known.into_iter().for_each(|(used, all)| self.fill(Fill { used, all, ..Fill::default() }));
    }

    pub fn efforts(&mut self, model: String, efforts: Vec<String>) {
        self.events.push(Event::Efforts { model, efforts });
    }

    pub fn who(&mut self, signed_in: Option<bool>, models: Vec<ModelInfo>, selected: Option<&str>) {
        self.events.push(Event::Who { signed_in, models, selected: selected.map(Into::into) });
    }

    pub fn named(&mut self, name: &str) {
        self.events.push(Event::Named(name.into()));
    }

    pub fn note(&mut self, words: String) {
        self.events.push(Event::Note(words));
    }

    pub fn offers(&mut self, words: &str) {
        self.events.push(Event::Offers(words.into()));
    }

    /// The end is told only of what was told, and nothing when that is what it was asked for.
    pub fn shortens(&mut self, on: bool) {
        let on = on && !self.told_to;
        if std::mem::replace(&mut self.shortens, on) || on {
            self.events.push(Event::Shortens(on));
        }
    }

    pub fn shortened(&mut self, it: Compacted) {
        self.shortens(false);
        self.events.push(Event::Shortened(it));
    }

    pub fn measured(&mut self, used: u64) {
        self.events.push(Event::Measured(used));
    }

    pub fn left(&mut self, count: usize, names: Vec<String>) {
        self.left = (count, names);
        self.tell_left();
    }

    /// The commands that run on, by the program's own names for them.
    pub fn runs_on(&mut self, commands: &HashMap<String, String>) {
        let mut names: Vec<_> = commands.values().cloned().collect();
        names.sort();
        let now = (names.len(), names);
        if self.left != now {
            self.left(now.0, now.1);
        }
    }

    /// A progress snapshot never starts a turn or revives a finished call.
    pub fn output(&mut self, part: &str, output: &str) {
        let Some((old, _)) = self.calls.get(part) else { return };
        if old.state == CallState::Running && old.tool == Tool::Run && !output.is_empty() {
            self.call(
                part,
                Call { out: crate::words::said(output), inked: crate::words::inked(output), ..old.clone() },
            );
        }
    }

    pub fn plan(&mut self, plan: Plan) {
        self.runs();
        self.events.push(Event::Plan(plan));
    }

    /// A list of steps without parts.
    pub fn steps(&mut self, steps: Vec<Step>) {
        self.plan(Plan { phases: vec![Phase { name: String::new(), steps }] });
    }

    /// `always`: a yes can hold for the rest of the talk.
    pub fn permission(&mut self, key: String, (tool, target): (Tool, String), always: bool, why: &str, request: Value) {
        self.leave(key, (tool, target), always, why, Wants::Leave, request);
    }

    /// `wants`: whether it said what it is about, or only a title.
    pub fn leave(&mut self, key: String, about: (Tool, String), always: bool, why: &str, wants: Wants, request: Value) {
        let ((tool, target), text) = (about.clone(), may(&about.0));
        self.ask(key, AskKind::Permission { tool, target, always }, text, why, wants, request);
    }

    pub fn ask(&mut self, key: String, kind: AskKind, text: String, why: &str, wants: Wants, request: Value) {
        self.runs();
        self.asks.insert(key.clone(), (kind.clone(), request));
        let (helper, site) = (self.asker.clone(), self.site.take());
        self.events.push(Event::Ask { key, kind, text, why: plain(why), wants, helper, site });
    }

    /// Several questions at once. The host sees one after the other; the program gets all answers together. All agents
    /// write them alike, and `name` is what the answers are sorted by.
    pub fn form(&mut self, id: Value, raw: Value, questions: &[Value], name: &str, wants: Wants) {
        let mut form = Form { id, raw, names: vec![], labels: vec![], got: vec![None; questions.len()] };
        for (at, question) in questions.iter().enumerate() {
            let choice = |option: &Value| Choice {
                label: text(&option["label"]).into(),
                note: text(&option["description"]).into(),
            };
            let options: Vec<Choice> = list(&question["options"]).iter().map(choice).collect();
            form.names.push(text(&question[name]).into());
            form.labels.push(options.iter().map(|option| option.label.clone()).collect());
            let free = question["isOther"].as_bool().unwrap_or(true) || options.is_empty();
            let kind = AskKind::Choice { options, many: question["multiSelect"] == true, free };
            let (key, words) = (format!("{}/{at}", key(&form.id)), text(&question["question"]).into());
            // "Colour" under "Which colour should it have?" is one word too many.
            let head = text(&question["header"]);
            let said = text(&question["question"]).to_lowercase().contains(&head.to_lowercase());
            self.ask(key, kind, words, if said { "" } else { head }, wants, Value::Null);
        }
        self.forms.push(form);
    }

    /// An answer of the person, which may be late or no answer to what was asked.
    fn answered(&mut self, name: &str, answer: Answer, speak: &mut impl Speak) {
        if !self.asks.get(name).is_some_and(|(kind, _)| answer.fits(kind)) {
            return;
        }
        let request = self.asks.remove(name).map(|(_, request)| request).unwrap_or_default();
        if !request.is_null() {
            return speak.answer(request, answer, self);
        }
        let at = self.forms.iter().position(|form| name.starts_with(&format!("{}/", key(&form.id))));
        if let Some(at) = at
            && self.forms[at].take(name, answer)
        {
            let form = self.forms.remove(at);
            speak.filled(form, self);
        }
    }

    fn instead(&mut self, name: &str, words: String, speak: &mut impl Speak) {
        if let Some((_, request)) = self.asks.remove(name) {
            speak.instead(request, words, self);
        }
    }

    /// Nova's own words, for the turn that runs.
    pub fn adds_news(&mut self, words: String) {
        self.news.push(words);
    }

    /// The program does not want to know any more.
    pub fn withdrawn(&mut self, id: &Value) {
        let id = key(id);
        let (opens, form) = (format!("{}{id}", crate::OPENS), format!("{id}/"));
        self.forms.retain(|it| key(&it.id) != id);
        let events = &mut self.events;
        self.asks.retain(|asked, _| {
            let gone = *asked == id || *asked == opens || asked.starts_with(&form);
            if gone {
                events.push(Event::NotAsked(asked.clone()));
            }
            !gone
        });
    }

    pub fn question(&mut self, text: &str, options: Vec<String>) {
        self.runs();
        self.events.push(Event::Question { text: text.into(), options });
    }

    /// No answer counts any more. Gives back what the program sent, and the forms.
    pub fn forget_asks(&mut self) -> (impl Iterator<Item = Value> + use<>, Vec<Form>) {
        let asks = std::mem::take(&mut self.asks).into_values().map(|(_, request)| request);
        (asks.filter(|request| !request.is_null()), std::mem::take(&mut self.forms))
    }

    pub fn needs_receipt(&mut self, key: &str) {
        self.needs_receipt.insert(key.into());
    }

    pub fn steered(&mut self, key: &str, taken: bool) {
        self.steer_outcome(key, Some(taken));
    }

    pub fn steer_outcome(&mut self, key: &str, taken: Option<bool>) {
        let Some(at) = self.steers.iter().position(|open| open == key) else { return };
        self.steers.remove(at);
        self.needs_receipt.remove(key);
        let taken = match taken {
            Some(taken) => taken,
            // An uncertain withdrawal cannot undo a confirmed delivery.
            None if key.starts_with(LEAVE_OUT) => false,
            None => {
                self.texts.remove(key);
                return;
            }
        };
        if key.starts_with(NEWS) {
            self.later.extend(self.texts.remove(key).filter(|_| !taken));
            return;
        }
        let event = if let Some(of) = key.strip_prefix(LEAVE_OUT) {
            match (taken, self.outs.remove(of)) {
                // It reads them in their order, so it has the one before as well.
                (true, Some(first)) if first != Some(false) => {
                    self.steers.retain(|open| open != of);
                    Event::LeftOut(of.into())
                }
                (_, Some(Some(taken))) => Event::Steered { key: of.into(), taken },
                // It did not take the second either, and nothing is known of the first.
                (false, Some(None)) => {
                    let of = of.to_owned();
                    return self.not_back(&of);
                }
                _ => return,
            }
        } else if let Some(first) = self.outs.get_mut(key) {
            *first = Some(taken);
            return;
        } else {
            Event::Steered { key: key.into(), taken }
        };
        self.texts.remove(key.strip_prefix(LEAVE_OUT).unwrap_or(key));
        self.events.push(event);
    }

    /// The program could not take these back, and nobody knows whether they were read. They stay as they were, and that
    /// is no `Steered`: one is told when the program says so.
    pub fn not_back(&mut self, key: &str) {
        if self.steers.iter().any(|open| open == key) {
            self.events.push(Event::NotBack(key.into()));
        }
    }

    /// The agent waits for an answer of the person and nothing of it works on. What is said then reaches it no later with
    /// that answer, and until then it can really be taken back.
    fn keeps(&self) -> bool {
        self.is_asking() && !self.calls.values().any(|(it, _)| it.tool == Tool::Agent && it.state == CallState::Running)
    }

    /// Into the turn that runs. Without one it goes with the next message, and begins none.
    fn says_news(&mut self, speak: &mut impl Speak) {
        if self.news.is_empty() || !self.running() || self.stopping || self.is_asking() {
            return;
        }
        self.said += 1;
        let (key, text) = (format!("{NEWS}{}", self.said), std::mem::take(&mut self.news).join("\n"));
        self.steers.push(key.clone());
        self.texts.insert(key.clone(), text.clone());
        speak.steer(key, text, vec![], self);
    }

    /// A word behind `/` counts only where the message begins, so with that one it waits for the next.
    fn with_news(&mut self, text: String) -> String {
        self.later.append(&mut self.news);
        if self.later.is_empty() || text.starts_with('/') {
            return text;
        }
        format!("{}\n\n{text}", std::mem::take(&mut self.later).join("\n"))
    }

    fn hands_over(&mut self, speak: &mut impl Speak) {
        for (key, text, files) in std::mem::take(&mut self.held) {
            if self.running() && !self.stopping {
                speak.steer(key, text, files, self);
            } else {
                self.steered(&key, false);
            }
        }
    }

    fn take_back(&mut self, key: &str, speak: &mut impl Speak) {
        if !self.steers.iter().any(|it| it == key) || self.outs.contains_key(key) {
            return;
        }
        if let Some(at) = self.held.iter().position(|it| it.0 == key) {
            self.held.remove(at);
            return self.steered(key, false);
        }
        if speak.gives_back() {
            return speak.take_back(key, self);
        }
        if self.running() && !self.stopping {
            let last = self.steers.iter().rfind(|it| !is_ours(it)).is_some_and(|it| it == key);
            let words = words::leave_out(self.texts.get(key).map_or("", |it| it), last);
            let out = format!("{LEAVE_OUT}{key}");
            self.outs.insert(key.into(), None);
            self.steers.push(out.clone());
            speak.steer(out, words, vec![], self);
        } else if !self.stopping {
            self.not_back(key);
        }
    }

    /// Said right before a turn ends: what its program calls this place in the talk.
    pub fn place(&mut self, place: &str) {
        self.events.extend((!place.is_empty()).then(|| Event::Place(place.into())));
    }

    /// Said before the turn ends at a limit, when that is not surely the everyday one: nothing may go on by itself and pay.
    pub fn pays(&mut self, pays: bool) {
        self.events.extend(pays.then_some(Event::Pays));
    }

    /// The prompt has its end, and so has a turn of its own that it got into.
    pub fn ended(&mut self, spent: Option<Spent>, why: Why) {
        if self.prompt.is_none() {
            return;
        }
        if why == Why::Done {
            self.began();
        }
        self.own_ended(None, why.clone());
        let key = self.prompt.take();
        self.over(key, spent, why);
    }

    /// The prompt will not get a turn. What the program does by itself goes on and ends first.
    pub fn refused(&mut self, why: Why) {
        if self.own() { self.refused = Some(why) } else { self.ended(None, why) }
    }

    /// A turn of its own is over.
    pub fn own_ended(&mut self, spent: Option<Spent>, why: Why) {
        if self.own() {
            self.over(None, spent, why);
            if let Some(why) = self.refused.take() {
                self.ended(None, why);
            }
        }
    }

    fn over(&mut self, key: Option<String>, spent: Option<Spent>, why: Why) {
        let why = match why {
            Why::Done => Why::Done,
            _ if self.stopping => Why::Stopped,
            Why::Failed(words) => self.failed(&words),
            why => why,
        };
        self.reason = None;
        self.flush_previews();
        // The program said that the turn is over and not that they are.
        if why == Why::Done {
            self.leave_commands();
        }
        let goes_on =
            |(call, _): &(Call, Instant)| call.behind && (call.state == CallState::Running || call.exit_unknown);
        for (part, (mut call, since)) in self.calls.extract_if(|_, it| !goes_on(it)) {
            self.ended.remove(&part);
            if call.report_exit.is_some() {
                self.cut.insert(part.clone());
            }
            if call.state == CallState::Running {
                self.cut.insert(part.clone());
                call.state = CallState::CutOff;
                call.took = Some(since.elapsed().as_millis() as i64);
                self.events.push(Event::Call { part, call });
            }
        }
        // It had room for every step of the longest turn.
        self.calls.shrink_to_fit();
        self.asks.clear();
        self.forms.clear();
        // An end without a count is that of another turn.
        if let Some(spent) = spent {
            self.events.push(Event::Spent(spent));
        }
        self.events.push(Event::Ended(key, why));
        self.turn = Turn::Idle;
        if !self.busy() {
            self.stopping = false;
            self.deadline = None;
        }
    }

    /// A request failed: the status of the answer, where its program tells it, its name for the error, and its words.
    pub fn refuses(&mut self, status: Option<u64>, name: &str, words: &str) -> Why {
        self.reason = Some(Reason::of(status, &format!("{name} {words}")));
        Why::Failed(words.into())
    }

    /// In the words that a person reads, and the reason before it.
    fn failed(&mut self, words: &str) -> Why {
        let reason = self.reason.unwrap_or_else(|| Reason::of(None, words));
        if reason != Reason::Other {
            self.events.push(Event::Refused(reason));
        }
        Why::Failed(plain(&reason.says(&self.label, words)))
    }

    /// The program is of no use any more.
    pub fn gone(&mut self, why: Why) {
        if self.gone {
            return;
        }
        self.gone = true;
        if let Some(it) = self.compacted.take() {
            self.shortened(it);
        }
        self.own_ended(None, Why::CutOff);
        self.ended(None, Why::CutOff);
        // Without a receipt the turn ends with these marked unsure.
        let unknown = std::mem::take(&mut self.needs_receipt);
        for key in std::mem::take(&mut self.steers).into_iter().filter(|it| !is_ours(it) && !unknown.contains(it)) {
            self.events.push(Event::Steered { key, taken: false });
        }
        for (key, first) in std::mem::take(&mut self.outs) {
            self.events.extend(first.map(|taken| Event::Steered { key, taken }));
        }
        let why = if let Why::Failed(words) = why { Why::Failed(plain(&nova_model::plainly(&words))) } else { why };
        self.events.push(Event::Gone(why));
    }
}

/// Ends the process of one command, when it is certain which one that is. True: it has ended.
async fn ends(process: &Process, known: &[u32], part: &str, desk: &Desk) -> bool {
    let Some((call, since)) = desk.calls.get(part) else { return false };
    let Some(mut all) = process.commands(known) else { return false };
    // Nothing is older than the call that started it. That one was heard of a moment later.
    let most = since.elapsed() + Duration::from_secs(2);
    all.retain(|it| it.age().is_none_or(|age| age <= most));
    if all.is_empty() {
        return call.behind;
    }
    match desk.runs_for(part, &all) {
        Some(ran) => {
            let ran = ran.clone();
            spawn_blocking(move || runs::stop(&ran)).await.unwrap_or(false)
        }
        None => false,
    }
}

/// Several questions a program asks at once, and the answers so far.
pub(crate) struct Form {
    /// The program's own number for the request, and what it sent.
    pub id: Value,
    pub raw: Value,
    names: Vec<String>,
    labels: Vec<Vec<String>>,
    got: Vec<Option<Vec<String>>>,
}

impl Form {
    /// True when it was the last answer.
    fn take(&mut self, key: &str, answer: Answer) -> bool {
        let at = key.rsplit('/').next().and_then(|at| at.parse::<usize>().ok());
        if let Some((at, got)) = at.and_then(|at| Some((at, self.got.get_mut(at)?))) {
            *got = Some(match answer {
                Answer::Picked(places) => places.iter().map(|place| self.labels[at][*place as usize].clone()).collect(),
                Answer::Words(words) => vec![words],
                _ => vec![],
            });
        }
        self.got.iter().all(Option::is_some)
    }

    /// Each question that got an answer. Empty when the person wanted none of them.
    pub fn answers(&self) -> impl Iterator<Item = (&String, &Vec<String>)> {
        let all = self.names.iter().zip(self.got.iter().flatten());
        all.filter(|(_, answers)| !answers.is_empty())
    }
}

/// A request's number as a key: the program may count or name.
pub(crate) fn key(id: &Value) -> String {
    id.as_str().map_or_else(|| id.to_string(), Into::into)
}

pub(crate) fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// A call that has just begun.
pub(crate) fn begun((tool, target): (Tool, String)) -> Call {
    let (result, out) = Default::default();
    Call { tool, target, result, out, ..Call::default() }
}

/// A talk that never begins.
pub(crate) fn refuse(words: String) -> Session {
    let (tell, _) = mpsc::channel(1);
    let (into, events) = mpsc::channel(1);
    _ = into.try_send(Event::Gone(Why::Failed(words)));
    Session { tell, events, straight: Straight::default() }
}

/// What stays in memory for one program that only waits: itself, its lines, and the room for what is on its way in and out.
static HOLDS: AtomicUsize = AtomicUsize::new(0);
/// The queues make room for so many at once.
const QUEUED: usize = 32;

/// How many programs of agents are here, and how many bytes stay in memory for them, whatever they do.
pub fn holds() -> (usize, usize) {
    let many = runs::many();
    (many, many * (HOLDS.load(Relaxed) + QUEUED * (size_of::<Event>() + size_of::<Tell>())))
}

/// Starts the program and keeps it for one thread.
pub(crate) fn start(speak: impl Speak, program: Option<Program>, args: Vec<String>, start: Start) -> Session {
    let (tell, tells) = mpsc::channel(64);
    let (into, events) = mpsc::channel(256);
    let straight = Straight::default();
    let short = speak.pieces().map(|reads| straight.source(reads));
    let speaks = async move {
        let label = speak.label().to_owned();
        let begin = |args: &[String]| match &program {
            None => Err(format!("{label} isn't installed on this computer.")),
            Some(_) if !start.folder.is_dir() => Err(format!("The folder {} doesn't exist.", start.folder.display())),
            Some(program) => Process::speaks(
                program,
                args,
                &start.folder,
                start.tools.as_ref().map_or(&[], |t| &t.env),
                short.clone(),
            )
            .map_err(|error| format!("Couldn't start {label}: {error}")),
        };
        match begin(&args) {
            Ok(process) => {
                let desk = Desk { label: label.clone(), ..Desk::new(Folder::new(&start.folder)) };
                let tree = speak_with(process, (args, begin), speak, desk, tells, (into.clone(), short.clone())).await;
                // As long as this holds `into`, whoever waits for its end does.
                tree.gone().await;
            }
            Err(words) => _ = into.send(Event::Gone(Why::Failed(words))).await,
        }
    };
    HOLDS.store(size_of_val(&speaks) + crate::process::HOLDS, Relaxed);
    tokio::spawn(speaks);
    Session { tell, events, straight }
}

async fn speak_with(
    mut process: Process,
    (mut args, begin): (Vec<String>, impl Fn(&[String]) -> Result<Process, String>),
    mut speak: impl Speak,
    mut desk: Desk,
    mut tells: mpsc::Receiver<Tell>,
    (into, short): (mpsc::Sender<Event>, Option<Source>),
) -> Arc<Tree> {
    // Said before the program was ready, or before the last turn was over. Without words: it is to shorten its memory.
    let mut waiting = VecDeque::new();
    let mut keep = None;
    // What ran before the first prompt is the program itself and its helpers, and no command.
    let mut own: Option<Vec<u32>> = None;
    let mut looks = Looks::default();
    let mut stopping_command = false;
    let mut pending = None;
    // When it is looked again whether what was left running is there.
    let mut look: Option<Instant> = None;
    speak.open(&mut desk);
    let mut names = None;
    // So many lines came from it, and whether the last thing that happened was one.
    let (mut lines, mut came) = (0, false);
    loop {
        if !std::mem::take(&mut came) {
            short.iter().for_each(Source::closes);
        }
        if stopping_command && !desk.stopping && !desk.gone {
            stopping_command = false;
            if !process.stop_commands(keep.as_deref().unwrap_or_default()).await {
                pending = Some(std::mem::take(&mut desk.events));
                let option = Choice { label: "End program".into(), note: "You can continue this session.".into() };
                desk.events.push(Event::Ask {
                    key: crate::END_PROGRAM.into(),
                    kind: AskKind::Choice { options: vec![option], many: false, free: false },
                    text: "The command is still running".into(),
                    why: "End the agent program and everything it started.".into(),
                    wants: Wants::Leave,
                    helper: None,
                    site: None,
                });
            }
        }
        if !desk.gone
            && pending.is_none()
            && desk.known.is_some()
            && !desk.busy()
            && let Some((key, said)) = waiting.pop_front()
        {
            keep = process.members();
            own = own.or_else(|| keep.clone());
            if let Some(own) = &own {
                if process.own.set(own.clone()).is_ok() {
                    #[cfg(target_os = "macos")]
                    process.tree.program().into_iter().for_each(crate::runs::starts::speaks);
                }
            }
            desk.tree = keep.clone().map(|known| (process.tree.clone(), known));
            desk.prompt = Some(key);
            desk.told_to = false;
            match said {
                Some((text, files, pick)) => {
                    let text = desk.with_news(text);
                    speak.say(text, files, pick, &mut desk);
                }
                None => {
                    desk.told_to = true;
                    speak.shorten(&mut desk);
                }
            }
        }
        if desk.gone {
            let last = desk.events.pop();
            desk.events.extend(waiting.drain(..).map(|(key, ..)| Event::Ended(Some(key), Why::CutOff)));
            desk.events.extend(last);
        }
        if desk.alone.is_empty() || desk.gone {
            look = None;
        } else if look.is_none_or(|at| at <= Instant::now()) {
            look = Some(Instant::now() + LOOKS);
            if let Some(all) = process.commands(own.as_deref().unwrap_or_default()) {
                desk.alone_there(&all);
            }
        }
        if desk.stopping || !desk.keeps() {
            desk.hands_over(&mut speak);
        }
        desk.says_news(&mut speak);
        desk.out.drain(..).for_each(|line| process.write(&line));
        looks.hears(&desk.events, desk.busy());
        names = names.filter(|_| !desk.events.iter().any(|event| matches!(event, Event::Named(_))));
        for event in std::mem::take(&mut desk.events) {
            if into.send(event).await.is_err() {
                return process.tree.clone();
            }
        }
        if desk.gone {
            return process.tree.clone();
        }
        if pending.is_none() && !desk.busy() && desk.known.is_some() && !waiting.is_empty() {
            continue;
        }
        let own = own.as_deref().unwrap_or_default();
        let deadline = desk.deadline;
        let refresh = desk.refresh;
        let prints = desk.printed.filter(|_| !desk.previews.is_empty());
        tokio::select! {
            biased;
            () = into.closed() => return process.tree.clone(),
            tell = tells.recv() => match tell {
                None => return process.tree.clone(),
                Some(Tell::Say { key, text, files, pick }) => {
                    waiting.push_back((key, Some((nova_model::explained(text), files, pick))))
                }
                Some(Tell::Shorten { key }) => waiting.push_back((key, None)),
                Some(Tell::Name(text)) => {
                    names = Some(Instant::now() + NAMES);
                    // A name needs nothing that the words name, and an answer can stand behind them.
                    speak.name(&nova_model::inert(&text), &mut desk);
                }
                Some(Tell::Steer { key, text, files }) => {
                    let text = nova_model::explained(text);
                    desk.steers.push(key.clone());
                    desk.texts.insert(key.clone(), text.clone());
                    if desk.keeps() && !desk.stopping && !speak.gives_back() {
                        desk.held.push_back((key, text, files));
                    } else if desk.running() && !desk.stopping {
                        speak.steer(key, text, files, &mut desk);
                    } else {
                        desk.steered(&key, false);
                    }
                }
                Some(Tell::ToHelper { key, part, text }) => {
                    desk.steers.push(key.clone());
                    desk.needs_receipt(&key);
                    speak.tell_helper(key, &part, nova_model::explained(text), &mut desk);
                }
                Some(Tell::TakeBack { key }) => desk.take_back(&key, &mut speak),
                Some(Tell::Answer { key, answer }) if pending.is_some() && key == crate::END_PROGRAM => {
                    desk.events.extend(pending.take().into_iter().flatten());
                    if answer == Answer::Picked(vec![0]) {
                        desk.gone(Why::Stopped);
                    } else {
                        for event in &mut desk.events {
                            if let Event::Ended(_, why) = event {
                                *why = Why::Failed("The command may still be running.".into());
                            }
                        }
                    }
                }
                Some(Tell::Stop) if pending.is_some() => {
                    desk.events.extend(pending.take().into_iter().flatten());
                    desk.gone(Why::Stopped);
                }
                // What runs, and the oldest prompt with it.
                Some(Tell::Stop) if !desk.stopping => {
                    let next = if desk.prompt.is_none() { waiting.pop_front() } else { None };
                    if desk.busy() {
                        desk.stopping = true;
                        desk.deadline = Some(Instant::now() + STOP);
                        stopping_command = desk.calls.values().any(|(call, _)| {
                            let runs = call.state == CallState::Running && !call.behind;
                            runs && matches!(call.tool, Tool::Run | Tool::Read | Tool::Search)
                        });
                        if stopping_command && let Some(ids) = &keep {
                            process.stop_now(ids);
                        }
                        speak.stop(&mut desk);
                    }
                    if let Some((key, ..)) = next {
                        desk.prompt = Some(key);
                        desk.refused(Why::Stopped);
                    }
                }
                Some(Tell::Stop) => {}
                Some(Tell::StopCall(part)) => {
                    // A helper in front ends with its call, which its program says went wrong.
                    if desk.going(&part).is_some_and(|call| call.tool == Tool::Agent && !call.behind) {
                        desk.ended.insert(part.clone());
                    }
                    if !speak.hears_a_stop() && desk.going(&part).is_some_and(|call| call.tool == Tool::Agent) {
                        desk.stops.insert(part.clone());
                    }
                    if let Some(call) = desk.going(&part)
                        && !((call.behind || call.tool == Tool::Agent) && speak.stop_call(&part, &mut desk))
                    {
                        let known = if call.behind { own } else { keep.as_deref().unwrap_or_default() };
                        match ends(&process, known, &part, &desk).await {
                            false => desk.still(&part),
                            true if call.behind => desk.call(&part, Call { state: CallState::CutOff, ..call }),
                            // Its program says what became of it.
                            true => _ = desk.ended.insert(part),
                        }
                    }
                }
                Some(Tell::Over) => desk.let_go(),
                Some(Tell::Answer { key, answer }) => {
                    // From here on it may read.
                    if desk.asks.contains_key(&key) {
                        desk.hands_over(&mut speak);
                    }
                    desk.answered(&key, answer, &mut speak);
                }
                Some(Tell::Instead { key, words }) => {
                    desk.instead(&key, words, &mut speak);
                    if !desk.is_asking() {
                        desk.hands_over(&mut speak);
                    }
                }
            },
            () = async move { sleep_until(deadline.unwrap_or_else(Instant::now)).await }, if deadline.is_some() => {
                if desk.known.is_none() {
                    desk.gone(Why::Failed(format!("{} didn't respond when it started.", speak.label())));
                } else {
                    desk.gone(Why::Stopped);
                }
            }
            () = sleep_until(prints.unwrap_or_else(Instant::now) + PRINTS), if prints.is_some() => {
                desk.flush_previews();
            }
            () = sleep_until(refresh.unwrap_or_else(Instant::now)), if refresh.is_some() && pending.is_none() => {
                desk.refresh = None;
                speak.refresh(&mut desk);
            }
            () = sleep_until(look.unwrap_or_else(Instant::now)), if look.is_some() => {}
            () = sleep_until(names.unwrap_or_else(Instant::now)), if names.is_some() => {
                speak.unnamed(&mut desk);
                desk.named("");
            }
            serves = looks.next(&process.tree, own) => desk.events.push(Event::Serves(serves)),
            line = process.lines.recv(), if pending.is_none() => match line {
                Some(line) => {
                    speak.hear(line, &mut desk);
                    (lines, came) = (lines + 1, true);
                    if !speak.hears_what_is_given() {
                        short.iter().for_each(|it| it.knows(lines));
                    }
                    if short.as_ref().is_some_and(Source::is_wanted) && desk.goes_on_so() && !speak.hears_each(&desk) {
                        desk.events.push(Event::Straight(lines));
                    }
                }
                None => {
                    let words = process.last_words().await;
                    if desk.known.is_none()
                        && speak.begins_with(&process.complaints(), &mut args)
                        && let Ok(anew) = begin(&args)
                    {
                        let was = std::mem::replace(&mut process, anew).tree.clone();
                        was.gone().await;
                        speak.open(&mut desk);
                        continue;
                    }
                    let known = speak.why_it_ended(&process.complaints());
                    desk.gone(Why::Failed(
                        known.unwrap_or_else(|| format!("{} stopped unexpectedly{words}", speak.label())),
                    ));
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Only keeps what it is given.
    #[derive(Default)]
    struct Hears(Vec<(Value, Answer)>, Vec<Vec<(String, Vec<String>)>>);

    impl Speak for Hears {
        fn label(&self) -> &str {
            "Hears"
        }
        fn open(&mut self, _: &mut Desk) {}
        fn hear(&mut self, _: Value, _: &mut Desk) {}
        fn say(&mut self, _: String, _: Vec<PathBuf>, _: Pick, _: &mut Desk) {}
        fn steer(&mut self, _: String, _: String, _: Vec<PathBuf>, _: &mut Desk) {}
        fn stop(&mut self, _: &mut Desk) {}
        fn answer(&mut self, request: Value, answer: Answer, _: &mut Desk) {
            self.0.push((request, answer));
        }
        fn filled(&mut self, form: Form, _: &mut Desk) {
            self.1.push(form.answers().map(|(name, got)| (name.clone(), got.clone())).collect());
        }
    }

    #[test]
    fn a_heading_that_the_question_says_already_is_not_said_again() {
        let mut desk = Desk::default();
        let asks = |header: &str| json!({"question": "Which colour should it have?", "header": header, "options": []});
        desk.form(json!(1), json!(null), &[asks("Colour"), asks("Look")], "question", Wants::Word);
        let whys: Vec<_> = desk
            .events
            .iter()
            .filter_map(|it| if let Event::Ask { why, .. } = it { Some(&**why) } else { None })
            .collect();
        assert_eq!(whys, ["", "Look"]);
    }

    /// Form 7 with two questions and permission 8 are open, and `then` happens before the person answers everything.
    fn answered(then: impl Fn(&mut Desk)) -> (Desk, Hears) {
        let (mut desk, mut hears) = (Desk::new(Folder::default()), Hears::default());
        let two = [json!({"id": "a", "options": [{"label": "x"}, {"label": "y"}]}), json!({"id": "b"})];
        desk.form(json!(7), Value::Null, &two, "id", Wants::Word);
        desk.permission("8".into(), (Tool::Run, "ls".into()), true, "", json!({"id": 8}));
        then(&mut desk);
        desk.answered("7/0", Answer::Picked(vec![1]), &mut hears);
        assert!(hears.1.is_empty(), "one of its two questions is still open");
        desk.answered("7/1", Answer::Words("z".into()), &mut hears);
        desk.answered("8", Answer::Allow, &mut hears);
        desk.answered("8", Answer::Deny, &mut hears);
        (desk, hears)
    }

    #[test]
    fn a_form_goes_back_whole_and_a_question_once() {
        let (_, Hears(answers, forms)) = answered(|_| {});
        assert_eq!(answers, [(json!({"id": 8}), Answer::Allow)]);
        let words = |it: &str| vec![it.to_owned()];
        assert_eq!(forms, [[("a".to_owned(), words("y")), ("b".to_owned(), words("z"))]]);
    }

    #[test]
    fn an_answer_to_what_is_not_asked_any_more_reaches_nobody() {
        let back = |desk: &mut Desk| [7, 8].iter().for_each(|id| desk.withdrawn(&json!(id)));
        let ends: [&dyn Fn(&mut Desk); 3] =
            [&back, &|desk| desk.own_ended(None, Why::Done), &|desk| _ = desk.forget_asks()];
        for end in ends {
            let (mut desk, hears) = answered(end);
            assert!(hears.0.is_empty() && hears.1.is_empty(), "{:?} {:?}", hears.0, hears.1);
            // A stop later on says no to what is open. That is nothing.
            let (asks, forms) = desk.forget_asks();
            assert_eq!((asks.count(), forms.len()), (0, 0));
        }
    }

    #[test]
    fn what_runs_on_is_told_in_the_same_order_each_time() {
        let mut desk = Desk::new(Folder::default());
        let names = ["d", "a", "c", "b", "e", "f"];
        desk.runs_on(&names.iter().map(|name| (format!("id-{name}"), (*name).to_owned())).collect());
        assert_eq!(desk.told(), [Event::Left(6, ["a", "b", "c", "d", "e", "f"].map(Into::into).into())]);
        desk.runs_on(&names.iter().map(|name| (format!("id-{name}"), (*name).to_owned())).collect());
        assert_eq!(desk.told().len(), 1, "nothing has changed");
    }

    /// What ends because the person stopped it did not go wrong. What went wrong before that did.
    #[test]
    fn a_command_that_was_stopped_is_cut_off_and_did_not_fail() {
        for (stopping, state) in [(false, CallState::Failed), (true, CallState::CutOff)] {
            let mut desk = Desk::new(Folder::default());
            let call = |state| Call { tool: Tool::Run, target: "sleep 60".into(), state, ..Call::default() };
            desk.call("a", call(CallState::Running));
            desk.stopping = stopping;
            desk.call("a", call(CallState::Failed));
            let told = desk.told();
            assert!(matches!(told.last(), Some(Event::Call { call, .. }) if call.state == state), "{told:?}");
        }
    }
}
