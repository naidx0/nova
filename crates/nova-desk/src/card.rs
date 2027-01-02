//! One thing in the Inbox, ready to be drawn: who it is from, what it is about, why, and each answer with what it does.
//! The buttons and the keys take it from here, so that both always do the same.

use crate::{
    Desk, Is,
    list::{Entry, Need},
    words,
};
use nova_model::{
    ASKS_REVIEW, Answer, AskId, CHECKS_FAILED, CallState, Checked, Choice, DONE_THERE, Decided, Decision, DecisionId,
    Does, ErrandId, Kind, LOOK_AT, LOOKS, MAIL, Ms, QUIET, Row, SETTLED, SOLVED, START, ServerId, Stands, ThingId,
    Tool, Way, WorkspaceId, Would, first_line, servers::Login,
};
use std::ops::Range;

/// More than this that somebody said is read as a letter, and what it is about stands over it.
const HEAD: usize = 90;
/// Two answers stand beside each other while both are this short, those of a decision a little less.
const SHORT: usize = 32;
const SHORT_WAY: usize = 28;

/// What a press does. The window does it, because it may have to show something for it.
#[derive(Clone, PartialEq, Debug)]
pub enum Press {
    Answer(ThingId, AskId, Answer),
    /// One more answer of several, or one less.
    Tick(AskId, u32),
    Decide(DecisionId, u32),
    /// The likely answer for all that stand in the row of this one, or each for itself.
    All(DecisionId),
    Apart(DecisionId),
    /// The answer with these words for all that are marked and offer it, or without words: later.
    Marked(Option<String>),
    /// The letter goes as it stands there, or its words are changed first.
    Send(DecisionId),
    Write(DecisionId),
    /// From now on Nova does at its service what the person presses, and this at once: this choice, or their words.
    Allow(DecisionId, Option<u32>),
    /// An agent looks at it in this project.
    LookIn(DecisionId, WorkspaceId),
    /// What it asked goes, and nothing has changed.
    Shut,
    /// The browser asks for this service, and the person does not want that after all.
    NotNow(ServerId),
    /// Own words for an agent that asks.
    Own(ThingId, AskId),
    Later(Need),
    /// It was put away, and is wanted now.
    Back(Need),
    /// What a decision is about, here or outside.
    Look(DecisionId),
    Open(ThingId),
    /// To an agent: a new thread with it in the box.
    Give(DecisionId),
    /// An agent reads it and says here what it thinks.
    Check(DecisionId),
    /// Nova asked it, so that is where it is answered.
    Nova(ErrandId),
    Rescue(ThingId),
    /// The message that somebody was changing goes, with the change or as it was.
    Changed(ThingId, bool),
    ThrowAway(ThingId),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Button {
    pub words: String,
    /// What there is to say about this answer.
    pub note: String,
    /// The likely one.
    pub main: bool,
    pub does: Press,
}

impl Button {
    fn new(words: impl Into<String>, does: Press) -> Self {
        Self { words: words.into(), note: String::new(), main: false, does }
    }

    fn main(words: impl Into<String>, does: Press) -> Self {
        Self { main: true, ..Self::new(words, does) }
    }
}

/// What is shown whole, between the reason and the answers.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Shows {
    #[default]
    Nothing,
    Command(String),
    /// Something the person wrote.
    Words(String),
    /// The answer with whose it is.
    Letter {
        whole: String,
        answer: Option<(&'static str, String)>,
    },
    Many(Vec<DecisionId>),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Card {
    /// Nova itself asks, so its face stands there.
    pub nova: bool,
    pub from: String,
    pub title: String,
    /// In a line: who asks, or one word for what it wants, then what it is about, the first thing to know of it, and the
    /// project.
    pub who: String,
    pub what: String,
    pub about: String,
    pub place: String,
    /// When it came. How long ago that is changes by itself, so whoever shows it counts.
    pub made: Option<Ms>,
    /// Why it asks, what Nova would do, and what goes on after the answer. `bright` is what Nova would take.
    pub reason: String,
    pub bright: Option<Range<usize>>,
    /// Lines added and removed.
    pub lines: Option<(u32, u32)>,
    pub shows: Shows,
    /// What speaks for each answer.
    pub speaks: Vec<String>,
    /// What an agent said that read it: whether it would take it, and then what is good and what is not.
    pub checked: Vec<(Option<bool>, String)>,
    /// Why the last answer did not count.
    pub came: String,
    /// It is on its way. There is nothing to answer until something comes of it.
    pub busy: bool,
    /// The answers in their order, which never changes for what is likely. The keys 1 to 9 are for them, unless it `allows`.
    pub answers: Vec<Button>,
    /// One of them gives a right, or cannot be taken back. A program that waits for a yes can ask for one with any words. A
    /// digit is typed by habit, so none has a number.
    pub allows: bool,
    /// They are sentences and stand below each other.
    pub tall: bool,
    /// Several of them can be chosen.
    pub many: bool,
    /// What else one can do. It stands behind three dots.
    pub quiets: Vec<Button>,
    /// What a press on its name opens. No button does that too.
    pub opens: Option<Button>,
    /// An agent hears own words in place of every answer.
    pub own: Option<Button>,
}

impl Card {
    /// The answer in this place. The first is 0. Its key does it where nothing is allowed by that.
    pub fn press(&self, n: usize) -> Option<&Press> {
        self.answers.get(n).map(|it| &it.does)
    }

    /// In place of the answers, the first time that something would go to its service.
    pub(crate) fn asks_first(&mut self, it: &Decision, choice: Option<u32>) {
        let service = crate::inbox::service(it);
        self.came = format!("Let Nova make the changes you click in {service}? Agents can still only read.");
        let does = choice.and_then(|n| Some(there(&it.choices.get(n as usize)?.label)?.0.to_owned()));
        let yes = does.unwrap_or_else(|| sends(it).replacen("Reply", "reply", 1).replacen("Comment", "comment", 1));
        self.answers = vec![Button::main(format!("Allow and {yes}"), Press::Allow(it.id, choice))];
        self.answers.push(Button::new("Not now", if choice.is_some() { Press::Shut } else { Press::Write(it.id) }));
        self.quiets.clear();
        self.allows = true;
    }

    /// In place of the answers: its name does not say in which project an agent has to look.
    pub(crate) fn asks_where(&mut self, id: DecisionId, all: Vec<(WorkspaceId, String)>) {
        self.came = "Which project is this for? Nova asks once and remembers it.".into();
        self.answers = all.into_iter().map(|(to, name)| Button::new(name, Press::LookIn(id, to))).collect();
        self.quiets = self.answers.split_off(self.answers.len().min(1));
        self.answers.push(Button::new("Not now", Press::Shut));
        self.tall = true;
    }

    /// One paragraph.
    fn because(&mut self, first: &str, would: &str, then: &str) {
        let alone = would.is_empty() && then.is_empty();
        let all = [if alone { first.trim().into() } else { ended(first) }, would.into(), ended(then)];
        self.reason = all.into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(" ");
        // Only what it would take, not why.
        self.bright = would.find(':').and_then(|end| Some(self.reason.find(would)?).map(|at| at..at + end));
    }
}

/// What an agent said of it, a line each.
fn checked_says(it: &Checked) -> Vec<(Option<bool>, String)> {
    match it {
        Checked::Reads => vec![(None, "An agent is reviewing it".into())],
        Checked::Not(why) => vec![(None, why.clone())],
        Checked::Read { good, bad, merge } => {
            let would = if *merge { "The agent recommends merging" } else { "The agent recommends not merging yet" };
            let lines =
                bad.iter().map(|it| (Some(false), it.clone())).chain(good.iter().map(|it| (Some(true), it.clone())));
            std::iter::once((None, would.into())).chain(lines).collect()
        }
    }
}

/// With a stop at its end.
fn ended(words: &str) -> String {
    let words = words.trim();
    format!("{words}{}", if words.is_empty() || words.ends_with(['.', '?', '!']) { "" } else { "." })
}

/// How far the answer to a letter is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Letter {
    /// It can go.
    Ready,
    /// Something in it only the person knows.
    Gap,
    Blank,
    /// Nobody can be answered there.
    Final,
}

/// What stands in brackets there, for the person to say.
fn gaps(words: &str) -> impl Iterator<Item = &str> {
    words.split('[').skip(1).filter_map(|part| Some(part.split_once(']')?.0)).filter(|gap| !gap.trim().is_empty())
}

/// The answer as it would go now: as the person changed it, else as Nova wrote it.
pub fn letter(it: &Decision, own: Option<&str>) -> Letter {
    let words = own.unwrap_or(&it.draft);
    // Brackets of the person are none of these.
    let open = || it.source == MAIL && gaps(&it.draft).any(|gap| words.contains(&format!("[{gap}]")));
    match () {
        () if !it.replies || it.busy => Letter::Final,
        () if words.trim().is_empty() => Letter::Blank,
        () if open() => Letter::Gap,
        () => Letter::Ready,
    }
}

/// The labels as their buttons say them.
fn would<'a>(it: Option<&Would>, mut labels: impl Iterator<Item = &'a str>) -> String {
    let label = it.and_then(|it| Some((labels.nth(it.choice as usize)?, &it.why)));
    label.map(|(label, why)| format!("Nova suggests \u{201c}{}\u{201d}: {why}.", label)).unwrap_or_default()
}

/// A pull request in few words: what it wants, the head it stands under among many, and its name.
fn pull(it: &Decision) -> Option<(&'static str, &str)> {
    let (begins, name) = it.title.split_once('"').filter(|_| it.source == "github")?;
    let who = match begins.trim_end() {
        LOOK_AT => "Review",
        CHECKS_FAILED => "Checks failed",
        "Merge" => "Ready",
        _ => return None,
    };
    Some((who, name.trim_end_matches('?').trim_end_matches('"')))
}

impl Desk {
    /// This thread is in somebody else's room.
    pub fn is_guest(&self, thing: ThingId) -> bool {
        self.road_of(thing).and_then(|road| self.computer_at(road)).is_some_and(|it| it.room)
    }

    /// What a need is about, in its own words.
    pub fn title_of(&self, need: Need) -> String {
        match need {
            Need::Asks(id) => {
                let says = self.questions(id).first().map(|q| q.text.to_owned());
                let says = says.or_else(|| Some(self.yes_at(id)?.1.to_owned()));
                // An agent may ask without a word, or from a computer that is away and never said which one.
                says.or_else(|| self.entry(id).map(|it| it.line))
                    .filter(|it| !it.trim().is_empty())
                    .unwrap_or_else(|| words::ASKS_SOMETHING.into())
            }
            Need::Decision(id) => self.decision(id).map(|it| it.title.clone()).unwrap_or_default(),
            Need::Errand(id) => match self.errand(id).map(|it| &it.state) {
                Some(Stands::Waits(asks)) => asks.clone(),
                _ => String::new(),
            },
            Need::Waits(_) => words::WERE_CHANGING.into(),
            Need::Typed(id) => first_line(self.paper(id).text).into(),
        }
    }

    /// Whether this answer of a session's card does no more than let its message go again, whatever a version called it.
    pub fn sends_again(&self, button: &Button) -> bool {
        let Press::Decide(id, n) = button.does else { return false };
        let does = |way: &Way| way.does == Does::Back && ![words::LEAVE_IT, words::GO_ON_THEN].contains(&&*way.label);
        self.decision(id).is_some_and(|it| it.choices.iter().position(does) == Some(n as usize))
    }

    /// What a line offers at its end: the likely answer, and to put it away. What cannot be taken back is not among
    /// them: that wants to be read first.
    pub fn short<'a>(&self, card: &'a Card) -> Vec<&'a Button> {
        let mild = |it: &&Button| match &it.does {
            Press::Decide(id, n) => self.way(*id, *n).is_some_and(|does| *does != Does::Final),
            Press::Answer(_, _, answer) => matches!(answer, Answer::Picked(_)),
            Press::All(_)
            | Press::Later(_)
            | Press::Look(_)
            | Press::Nova(_)
            | Press::Rescue(_)
            | Press::Changed(..)
            | Press::Back(_)
            | Press::Give(_)
            | Press::Check(_) => true,
            _ => false,
        };
        let away = |it: &&Button| matches!(it.does, Press::Later(_) | Press::Decide(..));
        card.answers.iter().find(|it| it.main).into_iter().chain(card.quiets.iter().find(away)).filter(mild).collect()
    }

    /// One need. `own` is a letter as the person changed it.
    pub fn card(&self, need: Need, own: Option<&str>) -> Option<Card> {
        let made = self.need_since(need);
        let title = self.title_of(need);
        let mut card = Card { who: self.about_what(need), what: title.clone(), title, made, ..Card::default() };
        if let Some(it) = self.session_of(need) {
            card.from = it.name.to_owned();
            if it.project != words::NO_PROJECT {
                card.from += &format!(" in {}", it.project);
            }
            card.from += &it.computer.map(|on| format!(", on {on}")).unwrap_or_default();
        } else {
            card.from.clone_from(&card.who);
        }
        match need {
            Need::Asks(id) => {
                self.asks(&mut card, id)?;
                card.came = self.chooses_again(id).into();
            }
            Need::Decision(id) => {
                let it = self.decision(id)?;
                match () {
                    () if it.source == MAIL => mail(&mut card, it, own),
                    () if it.came_in() => {
                        came(&mut card, it, own);
                        let service = it.there.as_ref().and_then(|(id, _)| self.server(*id));
                        if service.is_some_and(|it| it.login == Some(Login::Waiting)) && !it.came.is_empty() {
                            let id = it.there.as_ref()?.0;
                            (card.answers, card.quiets) = (vec![Button::new("Not now", Press::NotNow(id))], vec![]);
                        }
                    }
                    () => self.decides(&mut card, it),
                }
            }
            Need::Errand(id) => {
                card.reason.clone_from(&self.errand(id)?.what);
                card.answers = vec![Button::main("Answer", Press::Nova(id))];
            }
            Need::Waits(id) => {
                let held = self.thing(id)?.waiting.held.as_ref()?;
                card.shows = Shows::Words(held.draft.text.clone().into());
                card.reason = "This message and the ones after it are on hold.".into();
                card.answers = vec![
                    Button::main("Send edited", Press::Changed(id, true)),
                    Button::new("Send original", Press::Changed(id, false)),
                ];
                card.opens = Some(Button::new("Open", Press::Open(id)));
            }
            Need::Typed(id) => {
                card.title = "You wrote this for a session that no longer exists".into();
                card.shows = Shows::Words(self.paper(id).text.into());
                card.answers = vec![
                    Button::main("Open draft", Press::Rescue(id)),
                    Button::new("Discard draft", Press::ThrowAway(id)),
                ];
            }
        }
        card.allows |= card.answers.iter().any(|it| match &it.does {
            Press::Decide(id, n) => self.way(*id, *n) == Some(&Does::Final),
            does => matches!(does, Press::Send(_) | Press::Changed(..) | Press::ThrowAway(_)),
        });
        Some(card)
    }

    /// The session that asks or that stopped, when it is called by its name. "3 threads" are none.
    pub fn session_of(&self, need: Need) -> Option<Entry<'_>> {
        match need {
            Need::Asks(id) | Need::Waits(id) => self.entry(id),
            Need::Decision(id) => {
                let it = self.decision(id)?;
                // "3 sessions" is no session, whatever the first of them is called.
                let several = it.source != "trouble"
                    || it.from.split_once(' ').is_some_and(|(n, of)| of == "sessions" && n.parse::<u32>().is_ok());
                self.entry(it.about?.0).filter(|of| of.name == it.from || !several)
            }
            Need::Errand(_) | Need::Typed(_) => None,
        }
    }

    fn asks(&self, card: &mut Card, id: ThingId) -> Option<()> {
        let it = self.entry(id)?;
        card.nova = self.is_nova(id);
        card.about = it.computer.map(|on| format!("on {on}")).unwrap_or_default();
        card.who = it.name.to_owned();
        if it.project != words::NO_PROJECT {
            card.place = it.project.to_owned();
        }
        card.opens = Some(Button::new("Open", Press::Open(id)));
        let questions = self.questions(id);
        let Some(q) = questions.first() else {
            if let Some((at, _)) = self.yes_at(id) {
                card.reason = format!("Waiting for your approval on {at}.");
                card.quiets.push(self.reminds(Need::Asks(id)));
            }
            return Some(());
        };
        let would = would(q.would, q.choices.iter().map(|it| &*it.label));
        card.because(q.why, &would, &self.goes_on(id).unwrap_or_default());
        let give = |answer| Press::Answer(id, q.id, answer);
        card.allows = q.allows;
        if let Some(says) = q.always {
            card.quiets.push(Button::new(says, give(Answer::AllowAlways)));
        }
        if !self.is_guest(id) {
            card.quiets.push(self.reminds(Need::Asks(id)));
        }
        card.own = Some(Button::new(if q.free { words::OWN_WORDS } else { words::INSTEAD }, Press::Own(id, q.id)));
        if let Some(wants) = &q.wants {
            // In a line stands what it would do: that it asks for leave says the answer.
            if q.window.is_none() {
                let does =
                    wants.tool.filter(|it| **it != Tool::Run).map_or("", |it| words::verb(it, CallState::CutOff));
                card.what = format!("{does} {}", wants.thing).trim_start().into();
            }
            card.shows = Shows::Command(wants.whole.into());
            card.answers =
                vec![Button::main(words::ALLOW, give(Answer::Allow)), Button::new(words::DENY, give(Answer::Deny))];
        } else {
            let main = q.would.map_or(0, |it| it.choice);
            let one = |(n, it): (u32, &Choice)| Button {
                words: it.label.clone(),
                note: it.note.clone(),
                main: n == main,
                does: if q.many { Press::Tick(q.id, n) } else { give(Answer::Picked(vec![n])) },
            };
            card.answers = (0..).zip(q.choices).map(one).collect();
            // Two short answers and nothing to say about them stand beside each other.
            let short = |it: &Choice| it.note.is_empty() && it.label.chars().count() <= SHORT;
            (card.many, card.tall) = (q.many, q.many || q.choices.len() != 2 || !q.choices.iter().all(short));
        }
        Some(())
    }

    /// It is put away for a while, and says until when.
    fn reminds(&self, need: Need) -> Button {
        Button { note: self.later().1.into(), ..Button::new(words::LATER, Press::Later(need)) }
    }

    /// One of its answers as a person reads it: that a session goes on later has the hour.
    fn calls_way(&self, it: &Decision, label: &str) -> String {
        match it.until.filter(|_| label == words::GO_ON_THEN) {
            Some(until) => words::goes_on_when(until, self.now, self.ahead),
            None => words::of_choice(label).into(),
        }
    }

    /// What was answered, once it is.
    pub(crate) fn chosen(&self, it: &Decision, label: &str) -> String {
        let is = |label: &str| [words::GO_ON_THEN, &self.calls_way(it, words::GO_ON_THEN)].contains(&label);
        match it.until.filter(|_| is(label)) {
            Some(until) => words::goes_on_itself(until, self.now, self.ahead),
            None => says_chosen(it, label),
        }
    }

    /// This session goes on by itself when its plan opens: the person said so, and can still take that back.
    pub fn goes_on_later(&self, thing: ThingId) -> Option<(DecisionId, String)> {
        self.chosen_for_later(thing).map(|(it, label, _)| (it.id, self.chosen(it, label)))
    }

    /// The same under the last line of its talk. Where that says the hour already it is not said twice.
    pub fn goes_on_then(&self, thing: ThingId) -> Option<(DecisionId, String)> {
        let (it, label, until) = self.chosen_for_later(thing)?;
        let opens = words::opens(until, self.now, self.ahead);
        let last = self.rows(thing).checked_sub(1).and_then(|last| self.row(thing, last));
        let said = last.is_some_and(|row| matches!(&row.is, Is::Over(end, _) if end.says.ends_with(&opens)));
        Some((it.id, if said { words::THEN_BY_ITSELF.into() } else { self.chosen(it, label) }))
    }

    fn chosen_for_later(&self, thing: ThingId) -> Option<(&Decision, &str, Ms)> {
        self.thing(thing)?.limit?;
        self.rows.values().find_map(|held| {
            let Row::Decision(it) = &held.row else { return None };
            let Decided::Chosen { choice, .. } = it.state else { return None };
            let (label, until) = (&it.choices.get(choice as usize)?.label, it.until?);
            (label == words::GO_ON_THEN && it.is_about(thing) && until > self.now).then_some((it, &**label, until))
        })
    }

    fn decides(&self, card: &mut Card, it: &Decision) {
        let first = it.why.split_inclusive(". ").next().unwrap_or("").trim().trim_end_matches('.');
        if let Some((who, name)) = pull(it) {
            (card.place, card.who, card.what) = (std::mem::take(&mut card.who), who.into(), name.into());
            // Who asks, or which checks.
            let who = it.why.strip_suffix(ASKS_REVIEW);
            card.about = who.or(first.split_once(": ").map(|it| it.1)).unwrap_or(first).into();
        } else {
            card.about = first.into();
            if !it.from.is_empty() && !it.from.eq_ignore_ascii_case(&card.who) {
                card.place = std::mem::replace(&mut card.who, it.from.clone());
            }
        }
        let until = it.until.map(|until| words::opens(until, self.now, self.ahead) + " ");
        let why = ended(&(until.unwrap_or_default() + &it.why));
        let then = it.about.and_then(|(thing, _)| self.goes_on(thing)).unwrap_or_default();
        card.because(&why, &would(it.would.as_ref(), it.choices.iter().map(|it| words::of_choice(&it.label))), &then);
        card.lines = it.lines;
        if it.would.is_none() {
            let speaks = it.choices.iter().filter(|way| !way.speaks.is_empty());
            card.speaks = speaks.map(|way| format!("{}: {}", words::of_choice(&way.label), way.speaks)).collect();
        }
        card.came.clone_from(&it.came);
        card.busy = it.busy;
        if it.busy {
            return;
        }
        let would = it.would.as_ref().map(|it| it.choice);
        let open = |does| Some(Button::new("Open", does));
        card.opens = if it.url.is_some() || it.about.is_some() { open(Press::Look(it.id)) } else { None };
        let mut off = None;
        for (n, way) in (0..).zip(&it.choices) {
            let does = Press::Decide(it.id, n);
            match &way.does {
                // To look at it is what a press on its name does.
                Does::Open(Kind::Page { .. }) if way.label.starts_with("Look") => {
                    card.opens = card.opens.take().or(open(does))
                }
                Does::Back if way.label == words::LEAVE_IT && would != Some(n) => {
                    off = Some(Button::new(words::OFF_THE_LIST, does))
                }
                _ => card
                    .answers
                    .push(Button { main: would == Some(n), ..Button::new(self.calls_way(it, &way.label), does) }),
            }
        }
        let helps = |way: &Way| way.label == LOOKS || way.does == Does::Back && way.label != words::LEAVE_IT;
        let helped = it.choices.iter().any(helps);
        let comment = || Button::new(format!("Comment on {}", crate::inbox::service(it)), Press::Write(it.id));
        let mut dots = vec![];
        if it.source == "github" && !helped {
            let check = |words| Button::new(words, Press::Check(it.id));
            match &it.checked {
                _ if it.title.starts_with(CHECKS_FAILED) => {
                    card.answers.push(Button::new(words::GIVE, Press::Give(it.id)))
                }
                None | Some(Checked::Not(_)) => card.answers.push(check(words::CHECK)),
                Some(Checked::Reads) => {}
                Some(Checked::Read { .. }) => dots.push(check("Check again")),
            }
            // It is read before it is approved, or run again.
            let reads = card.answers.last().is_some_and(|it| matches!(it.does, Press::Check(_) | Press::Give(_)));
            if reads && !it.title.starts_with("Merge") {
                card.answers.rotate_right(1);
            }
        }
        let warns = matches!(&it.checked, Some(Checked::Read { merge: false, .. }));
        if let Some(checked) = &it.checked {
            card.checked = checked_says(checked);
            card.about.clone_from(&card.checked[0].1);
        }
        // Then one says there what one thinks. When the check advises against merging, commenting comes first.
        if it.replies && warns {
            card.answers.insert(0, comment());
            for answer in &mut card.answers[1..] {
                answer.main = false;
            }
        } else if it.replies && card.answers.is_empty() {
            card.answers.push(comment());
        } else if it.replies {
            dots.insert(0, comment());
        }
        // What nothing helps with can only go.
        card.answers.extend(off.take_if(|_| card.answers.is_empty()));
        if let Some(first) = card.answers.first_mut().filter(|_| would.is_none() && (!warns || it.replies)) {
            first.main = true;
        }
        card.tall = card.answers.len() > 2 || card.answers.iter().any(|it| it.words.chars().count() > SHORT_WAY);
        dots.push(self.reminds(Need::Decision(it.id)));
        card.quiets = dots.into_iter().chain(off).collect();
    }

    /// Letters that want nothing: one answer fits all of them.
    pub fn card_of(&self, ids: &[DecisionId]) -> Option<Card> {
        let all: Vec<&Decision> = ids.iter().filter_map(|id| self.decision(*id)).collect();
        let id = all.iter().map(|it| it.id).min()?;
        let n = all.len();
        let names: Vec<String> = all.iter().map(|it| it.from.clone()).collect();
        let about = match &names[..] {
            [a, b, rest @ ..] if rest.len() > 1 => format!("{a}, {b} and {} more", rest.len()),
            _ => words::and(names),
        };
        let made = all.iter().map(|it| it.made).max()?;
        let title = format!("{n} need no action");
        Some(Card {
            from: "Email".into(),
            who: "Email".into(),
            what: title.clone(),
            title,
            about,
            made: Some(made),
            shows: Shows::Many(all.iter().map(|it| it.id).collect()),
            answers: vec![
                Button::main(format!("Mark all {n} as done"), Press::All(id)),
                Button::new("Review one by one", Press::Apart(id)),
            ],
            ..Card::default()
        })
    }

    /// Something that was put away until then.
    pub fn card_away(&self, need: Need, until: Ms) -> Card {
        let about = self.later_until(until);
        let was = self.card(need, None).unwrap_or_default();
        let mut card = Card {
            from: about.clone(),
            title: self.title_of(need),
            who: was.who,
            what: was.what,
            about,
            answers: vec![Button::main("Restore", Press::Back(need))],
            ..Card::default()
        };
        if let Need::Asks(thing) = need {
            card.because("", "", &self.goes_on(thing).unwrap_or_default());
            card.opens = Some(Button::new("Open", Press::Open(thing)));
        }
        card
    }

    /// What happens while the person does nothing: who works, who has gone silent, what comes next, and who is away.
    pub fn goes_on_without(&self) -> Vec<Goes> {
        let running = self.busy_now();
        let mut all = match running.len() {
            0 => vec![],
            1 => vec![Goes::plain("1 agent continues without you.")],
            n => vec![Goes::plain(format!("{n} agents continue without you."))],
        };
        // One that may be stuck does not go on.
        let still = running.iter().filter_map(|id| Some((self.still(*id)?, *id))).max();
        if let Some((ms, it)) = still.and_then(|(ms, id)| Some((ms, self.entry(id)?))) {
            let before = format!("No message from {} for ", it.name);
            all.push(Goes { before, time: Some(self.now() - ms), behind: ".".into() });
        }
        let now = self.now();
        let next = self.routines().into_iter().filter_map(|it| Some((it.next.filter(|at| *at > now)?, it)));
        if let Some((at, it)) = next.min_by_key(|(at, _)| *at) {
            let what = it.called();
            all.push(Goes { before: "Starts automatically in ".into(), time: Some(at), behind: format!(": {what}.") });
        }
        // One whose line is being made may be here in a moment.
        let gone = self.own_computers().into_iter().map(|it| it.1).filter(|it| it.reach == crate::Reach::Away);
        let (silent, away): (Vec<_>, Vec<_>) = gone.partition(|it| it.words == words::SILENT);
        let called = |all: Vec<crate::Computer<'_>>| all.into_iter().map(|it| it.name.to_owned()).collect();
        all.extend(words::are_away(called(away), called(silent)).map(Goes::plain));
        all
    }
}

/// A sentence of what goes on, and the moment that it says how long it is to. That changes by itself, so whoever shows it counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goes {
    pub before: String,
    pub time: Option<Ms>,
    pub behind: String,
}

impl Goes {
    fn plain(words: impl Into<String>) -> Self {
        Self { before: words.into(), time: None, behind: String::new() }
    }

    /// All of it, so long after its moment, or before it with less than nothing.
    pub fn says(&self, ms: Ms) -> String {
        let time = self.time.map(|_| words::between(ms)).unwrap_or_default();
        format!("{}{time}{}", self.before, self.behind)
    }
}

/// To what somebody said. Nothing: it was not said to the person.
fn answers(it: &Decision) -> Option<String> {
    let name = if it.from == crate::inbox::service(it) { String::new() } else { format!(" to {}", it.from) };
    it.same.starts_with("said ").then(|| format!("Reply{name}"))
}

/// The button with which the person's words leave. It says who gets them.
pub fn sends(it: &Decision) -> String {
    let Some((_, on)) = &it.there else { return "Send".into() };
    let who = answers(it).unwrap_or("Comment".into());
    let whole = format!("{who} on {on}");
    if on.is_empty() || whole.chars().count() > SHORT { who } else { whole }
}

/// What a press does there: in the question before the first one, and once it is so.
fn there(label: &str) -> Option<(&'static str, &'static str)> {
    Some(match label {
        START => ("start it", "is in progress"),
        DONE_THERE => ("mark it as done", "is done"),
        SOLVED => ("mark it as resolved", "is resolved"),
        QUIET => ("mute it until it gets worse", "is muted until it gets worse"),
        SETTLED => ("resolve it", ""),
        _ => return None,
    })
}

/// What was chosen, afterwards: "PAY-12 is in progress".
fn says_chosen(it: &Decision, label: &str) -> String {
    match (there(label), &it.there) {
        (Some((_, is)), Some((_, name))) if !is.is_empty() => format!("{name} {is}"),
        _ if label == SETTLED => "Resolved".into(),
        _ if [words::LEAVE_IT, words::of_choice(words::LEAVE_IT), words::OFF_THE_LIST].contains(&label) => {
            words::TAKEN_OFF.into()
        }
        _ => words::of_choice(label).into(),
    }
}

/// News from a service. What somebody said to the person there they answer here.
fn came(card: &mut Card, it: &Decision, own: Option<&str>) {
    card.place = crate::inbox::service(it).into();
    if !it.from.is_empty() && it.from != card.from {
        card.from += &format!(", {}", it.from);
        card.who.clone_from(&it.from);
    }
    (card.about, card.reason) = (it.why.clone(), it.why.clone());
    (card.came, card.busy) = (it.came.clone(), it.busy);
    let (id, state) = (it.id, letter(it, own));
    let answer = (state == Letter::Ready).then(|| ("Your reply", own.unwrap_or(&it.draft).to_owned()));
    let long = it.whole.contains('\n') || it.whole.chars().count() > HEAD;
    if long {
        card.title = it.why.strip_prefix("On ").unwrap_or(&it.why).into();
        card.reason.clear();
    }
    if answer.is_some() || long {
        card.shows = Shows::Letter { whole: if long { it.whole.clone() } else { String::new() }, answer };
    }
    if it.busy {
        return;
    }
    let (done, give) = (|words| Button::new(words, Press::Decide(id, 0)), Button::new(words::GIVE, Press::Give(id)));
    card.opens = it.url.is_some().then(|| Button::new("Open", Press::Look(id)));
    let write = |words: String| Button::new(words, Press::Write(id));
    let mine = match (state, answers(it)) {
        (Letter::Ready, _) => vec![Button::new(sends(it), Press::Send(id)), write("Edit".into())],
        (Letter::Blank, Some(answer)) => vec![write(if it.choices.len() > 1 { sends(it) } else { answer })],
        _ => vec![],
    };
    let say =
        (state == Letter::Blank && mine.is_empty()).then(|| write(format!("Comment on {}", crate::inbox::service(it))));
    // What one can press there. The first of all is that it is seen.
    let acts =
        (0..).zip(&it.choices).skip(1).map(|(n, way)| Button::new(words::of_choice(&way.label), Press::Decide(id, n)));
    let large = if mine.is_empty() { 2 } else { mine.len() };
    let mut all: Vec<_> = mine.into_iter().chain(acts).collect();
    if all.is_empty() {
        all.push(done("Done"));
    }
    if all.iter().all(|it| it.words != words::of_choice(LOOKS)) {
        all.push(give);
    }
    if all.iter().all(|it| it.words != "Done") {
        all.push(done(if all.len() < 2 { "Done" } else { words::OFF_THE_LIST }));
    }
    let rest = all.split_off(large);
    (card.answers, card.quiets) = (all, say.into_iter().chain(rest).collect());
    card.answers[0].main = true;
}

/// A letter to read, with the answer to it.
fn mail(card: &mut Card, it: &Decision, own: Option<&str>) {
    let id = it.id;
    (card.from, card.who, card.place) = (format!("{}, Email", it.from), it.from.clone(), "Email".into());
    (card.came, card.busy) = (it.came.clone(), it.busy);
    let state = letter(it, own);
    let by = if own.is_some() { "Your reply" } else { "Draft by Nova" };
    let answer = matches!(state, Letter::Ready | Letter::Gap).then(|| (by, own.unwrap_or(&it.draft).to_owned()));
    let whole = if it.whole.is_empty() { &it.why } else { &it.whole };
    card.shows = Shows::Letter { whole: whole.clone(), answer };
    if it.busy {
        return;
    }
    let (write, done) = (Press::Write(id), Press::Decide(id, 0));
    card.answers = match state {
        Letter::Ready => vec![Button::main("Send", Press::Send(id)), Button::new("Edit", write)],
        Letter::Gap => vec![Button::main("Finish draft", write)],
        Letter::Blank => vec![Button::main("Reply", write)],
        Letter::Final => vec![Button::main("Done", done.clone())],
    };
    if state != Letter::Final {
        card.quiets.push(Button::new(words::OFF_THE_LIST, done));
    }
    card.opens = it.url.is_some().then(|| Button::new("Open", Press::Look(id)));
}
