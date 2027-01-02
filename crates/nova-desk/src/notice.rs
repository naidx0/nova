//! What reaches the person, and all that is said of it. The card in the window, the message of a Mac or of Windows, the
//! phone page and the line in the Inbox only draw a `Notice`. None of them has words of its own.

use crate::{Button, Card, Desk, Need, Press, Shows, Sign, View, came::Id, words};
use nova_model::{
    Answer, Decision, Does, Ms, ThingId, Tool,
    brain::{self, DoTalk},
};
use std::hash::{DefaultHasher, Hash, Hasher};

/// In their order, wherever several stand under each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tells {
    /// An agent wants to do something that needs a yes.
    Asks,
    Question,
    /// Somebody waits for a word of the person.
    Waits,
    Failed,
    Limit,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum About {
    Need(Need),
    Talk(Id),
    Done(ThingId),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Press(Press),
    Talk(Id, DoTalk),
    /// Where all of it stands: `leads`.
    Open,
    /// It cannot be put away. Only what called goes, and it waits in the Inbox.
    Goes,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub words: String,
    /// The likely one. Of a question none is: Nova has no opinion there.
    pub main: bool,
    pub does: Act,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub of: About,
    pub tells: Tells,
    pub sign: Sign,
    /// What it came in as, for its picture. Nothing: the sign says it.
    pub came: Option<brain::Kind>,
    pub who: String,
    /// The project or the source, and the computer when it is another one.
    pub place: String,
    pub at: Ms,
    /// One sentence.
    pub what: String,
    /// The command, or the first words. At most two lines.
    pub more: String,
    pub runs: bool,
    /// Why it is there again, small under all of it.
    pub note: String,
    /// At most two, and then "Later". Of what is only good to know there is none.
    pub answers: Vec<Reply>,
    pub leads: View,
}

/// So long are they at most, in letters. A command of this length is seen whole in every place, also in the messages of the
/// systems, which cut what is longer.
pub const WHAT: usize = 80;
pub const MORE: usize = 96;
pub const COMMAND: usize = 76;
const LINE: usize = COMMAND / 2;
/// Who was away from work that took so long wants to know that it is done.
const LONG: Ms = 60_000;
/// An answer has room beside another one.
const ANSWER: usize = 24;

/// On one line, and with its end cut off where it is too long.
fn cut(it: &str, most: usize) -> String {
    let all = it.split_whitespace().collect::<Vec<_>>().join(" ");
    if all.chars().count() <= most {
        return all;
    }
    let head: String = all.chars().take(most - 1).collect();
    let end = head.rfind(' ').filter(|end| *end > most / 2).unwrap_or(head.len());
    format!("{}\u{2026}", head[..end].trim_end_matches([',', '.', ' ', ':']))
}

/// All of it stands there, and nothing in it hides or turns round what one reads.
fn whole(it: &str) -> bool {
    let hides = |c: char| {
        c.is_control() && c != '\n'
            || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    };
    let mut lines = it.trim_end().split('\n');
    let fits = match (lines.next(), lines.next(), lines.next()) {
        (Some(one), None, _) => one.chars().count() <= COMMAND,
        (Some(one), Some(two), None) => [one, two].iter().all(|it| it.chars().count() <= LINE),
        _ => false,
    };
    fits && !it.contains(hides)
}

fn may(tool: Option<&Tool>, says: &str) -> String {
    match tool {
        Some(Tool::Run) => "Allow this command?".into(),
        Some(Tool::Write) => "Allow this change?".into(),
        Some(Tool::Read) => "Allow reading this?".into(),
        Some(Tool::Search) => "Allow searching here?".into(),
        Some(Tool::Web) => "Allow opening this address?".into(),
        // A longer question says more, such as that this helper asks nobody, and here one answers it as well.
        Some(Tool::Agent) if says.len() <= "Allow another agent?".len() => "Allow another agent?".into(),
        _ => cut(says, WHAT),
    }
}

fn source(kind: brain::Kind) -> &'static str {
    match kind {
        brain::Kind::Mail => "Email",
        brain::Kind::Message => "Messages",
        brain::Kind::Meeting => "Meetings",
        brain::Kind::Agent | brain::Kind::Service => "",
    }
}

impl Reply {
    fn new(words: impl Into<String>, does: Act) -> Self {
        Self { words: words.into(), main: false, does }
    }

    fn open() -> Self {
        Self::new(words::OPEN, Act::Open)
    }
}

impl From<&Button> for Reply {
    fn from(it: &Button) -> Self {
        Self::new(it.words.clone(), Act::Press(it.does.clone()))
    }
}

impl Notice {
    /// On one line: what it is, and the first words.
    pub fn line(&self) -> String {
        [&*self.what, &*self.more, &*self.note].into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(". ")
    }

    /// Under its name in the message of a system.
    pub fn body(&self) -> String {
        if self.answers.is_empty() { self.line() } else { self.lines() }
    }

    fn lines(&self) -> String {
        let all = [&*self.what, &*self.more, &*self.note].into_iter().filter(|it| !it.is_empty());
        all.collect::<Vec<_>>().join("\n")
    }

    /// Another question of the same session has another one, and so has one whose words changed. An answer goes by it.
    pub fn key(&self) -> String {
        let mut hash = DefaultHasher::new();
        // Until when "Later" is goes on by itself.
        let answers = self.answers.iter().filter(|it| it.words != words::LATER).collect::<Vec<_>>();
        format!("{:?} {} {} {} {} {answers:?}", self.of, self.at, self.what, self.more, self.note).hash(&mut hash);
        format!("{:?} {:x}", self.tells, hash.finish()).to_lowercase().replace(' ', "-")
    }
}

/// Several at once are one message.
pub fn several(all: &[Notice]) -> (String, String) {
    let who = |it: &Notice| it.who.clone();
    let many = all.len();
    let says = if all.iter().all(|it| it.tells == Tells::Done) {
        format!("{many} are done")
    } else if all.iter().all(|it| it.answers.is_empty()) {
        format!("{many} updates")
    } else {
        format!("{many} need you")
    };
    (says, cut(&words::and(all.iter().map(who).collect()), MORE))
}

impl Desk {
    /// Nothing came since `take` that it would tell.
    pub fn has_told_all(&self) -> bool {
        self.outs.is_empty() && !self.stale && self.typing.is_empty()
    }

    /// All that could reach the person now, and since when. In their order, the newest of a kind first.
    pub fn tells(&self) -> Vec<(About, Ms)> {
        let needs = self.needs().iter().filter_map(|it| Some((About::Need(*it), self.need_since(*it)?)));
        // Asked in every picture, so nobody goes through all that is open for it.
        let done = self.rows.fresh().map(|it| (About::Done(it.id), it.touched));
        needs.chain(self.waiting().map(|it| (About::Talk(it.id), it.at))).chain(done).collect()
    }

    /// Whether it may come over what the person does in another program. An agent that cannot go on may, what went wrong, and
    /// that something is done which took long. Letters stand in the Inbox with its number.
    pub fn comes_over(&self, of: About) -> bool {
        let long = |id| {
            let last = self.thing(id).and_then(|it| it.times.last.last());
            last.is_some_and(|it| it.until.unwrap_or(self.now()) - it.from >= LONG)
        };
        self.calls_for_all()
            || match of {
                About::Need(Need::Decision(id)) => {
                    self.session_of(Need::Decision(id)).is_some()
                        || self.decision(id).is_none_or(|it| it.source == "trouble")
                }
                About::Need(_) => true,
                About::Done(id) => long(id),
                About::Talk(_) => false,
            }
    }

    pub fn notice(&self, of: About) -> Option<Notice> {
        match of {
            About::Need(need) => self.notice_need(need),
            About::Talk(id) => {
                let it = self.waiting_one(id)?;
                let (what, more) = crate::table::beside(it);
                let card = it.card.and_then(|id| self.decision(id)).filter(|it| it.replies && !it.busy);
                let reply = match card {
                    Some(it) => Reply::new(words::REPLY, Act::Press(Press::Write(it.id))),
                    None => Reply::open(),
                };
                let answers = vec![
                    Reply { main: true, ..reply },
                    Reply::new(words::DONE, Act::Talk(id, DoTalk::Done)),
                    Reply::new(words::LATER, Act::Talk(id, DoTalk::Later(self.later().0))),
                ];
                Some(Notice {
                    of,
                    tells: Tells::Waits,
                    sign: Sign::NeedsYou,
                    came: Some(it.kind),
                    who: it.who.clone(),
                    place: source(it.kind).into(),
                    at: it.at,
                    what: cut(what, WHAT),
                    more: cut(more, MORE),
                    runs: false,
                    note: String::new(),
                    answers,
                    leads: View::Control,
                })
            }
            About::Done(id) => {
                let it = self.entry(id)?;
                let more = cut(&it.line, MORE);
                Some(Notice {
                    of,
                    tells: Tells::Done,
                    sign: Sign::New,
                    came: None,
                    who: it.name.to_owned(),
                    place: self.place_of(id),
                    at: self.thing(id)?.touched,
                    what: words::DONE.into(),
                    more: if more == words::DONE { String::new() } else { more },
                    runs: false,
                    note: String::new(),
                    answers: vec![],
                    leads: View::Thing(id),
                })
            }
        }
    }

    /// Said where the question stands that they believe to have answered. Mostly nothing.
    pub(crate) fn chooses_again(&self, thing: ThingId) -> &'static str {
        let open = self.questions(thing).first().map(|it| it.id);
        let again = open.is_some() && self.refused.values().any(|now| *now == open);
        if again { words::CHOOSE_AGAIN } else { "" }
    }

    /// It is said once: on the card that comes or in the Inbox, and at the foot when neither shows it.
    pub(crate) fn answer_refused(&mut self, thing: ThingId, ask: nova_model::AskId, why: &str) {
        let now = self.questions(thing).first().map(|it| it.id);
        self.refused.insert(ask, now);
        let lists = |view: &View| *view == View::Thing(thing) || matches!(view, View::New(_));
        let card = self.calls() && !self.tab().is_some_and(|tab| tab.views().iter().any(lists));
        if now.is_none() {
            self.say_note(why);
        } else if self.front() != View::Control && !card {
            self.say_note(words::CHOOSE_AGAIN);
        }
    }

    /// Its computer did not take the person's answer.
    pub(crate) fn is_refused(&self, ask: nova_model::AskId) -> bool {
        self.refused.contains_key(&ask)
    }

    /// It is an answer and nothing more, so it is given where one is. Every other one leads into the window.
    pub fn is_given_there(&self, it: &Reply) -> bool {
        match &it.does {
            Act::Press(Press::Answer(..) | Press::Later(_)) | Act::Talk(..) | Act::Goes => true,
            Act::Press(Press::Decide(id, n)) => matches!(self.way(*id, *n), Some(Does::Back | Does::There)),
            Act::Press(_) | Act::Open => false,
        }
    }

    /// What the button of a list that is shut says of all in it: that one needs the person, else that one is done and new.
    pub fn sign_of_all(&self) -> Sign {
        let all = self.tells();
        let needs = |it: &(About, Ms)| matches!(it.0, About::Need(need) if self.session_of(need).is_some());
        if all.iter().any(needs) {
            Sign::NeedsYou
        } else if all.iter().any(|it| matches!(it.0, About::Done(_))) {
            Sign::New
        } else {
            Sign::None
        }
    }

    /// Both are the same thing. A question that comes again is another one, a card that changes is not.
    pub fn is_same(a: (About, Ms), b: (About, Ms)) -> bool {
        a.0 == b.0 && (a.1 == b.1 || matches!(a.0, About::Need(Need::Decision(_))))
    }

    /// The project, and the computer when it is not this one.
    fn place_of(&self, id: ThingId) -> String {
        let Some(it) = self.entry(id) else { return String::new() };
        let project = Some(it.project).filter(|it| *it != words::NO_PROJECT);
        project.into_iter().chain(it.computer).collect::<Vec<_>>().join(", ")
    }

    fn notice_need(&self, need: Need) -> Option<Notice> {
        let card = self.card(need, None)?;
        let session = self.session_of(need).map(|it| (it.id, it.name.to_owned()));
        let decision = if let Need::Decision(id) = need { self.decision(id) } else { None };
        let sign = self.need_sign(need);
        let place = match (&session, decision) {
            (Some((id, _)), _) => self.place_of(*id),
            (None, Some(it)) if it.source != "trouble" => crate::inbox::service(it).into(),
            _ => String::new(),
        };
        let from = decision.map(|it| it.from.clone()).filter(|it| !it.is_empty());
        let mut it = Notice {
            of: About::Need(need),
            tells: match sign {
                Sign::Limit => Tells::Limit,
                Sign::Stopped => Tells::Failed,
                _ => Tells::Question,
            },
            sign,
            came: None,
            who: session.as_ref().map(|it| it.1.clone()).or(from).unwrap_or_else(|| card.who.clone()),
            place,
            at: self.need_since(need).unwrap_or_default(),
            what: cut(&card.title, WHAT),
            more: String::new(),
            runs: false,
            note: String::new(),
            answers: vec![],
            leads: session.map_or(View::Control, |it| View::Thing(it.0)),
        };
        if it.place == it.who {
            it.place.clear();
        }
        match (need, decision) {
            (Need::Asks(id), _) => {
                self.asked_of(&mut it, id, &card);
                it.note = self.chooses_again(id).into();
            }
            (_, Some(of)) => self.decides_on(&mut it, of, &card),
            _ => {
                it.more = cut(&card.reason, MORE);
                it.answers = card.answers.iter().take(1).map(Reply::from).collect();
            }
        }
        // It is always the last one, whatever can be put away.
        let later = card.quiets.iter().find(|it| matches!(it.does, Press::Later(_)));
        let later = later.map_or(Act::Goes, |it| Act::Press(it.does.clone()));
        it.answers.push(Reply::new(words::LATER, later));
        Some(it)
    }

    fn asked_of(&self, it: &mut Notice, id: ThingId, card: &Card) {
        let questions = self.questions(id);
        let Some(q) = questions.first() else {
            it.answers = vec![Reply::open()];
            return;
        };
        let answers = card.answers.iter().map(Reply::from);
        let Shows::Command(command) = &card.shows else {
            let labels = || q.choices.iter().map(|it| it.label.clone()).collect::<Vec<_>>();
            let two = !q.many
                && matches!(q.choices.len(), 1 | 2)
                && q.choices.iter().all(|it| it.label.chars().count() <= ANSWER);
            it.more = cut(q.why, MORE);
            if two {
                it.answers = answers.collect();
            } else {
                if it.more.is_empty() {
                    it.more = cut(&words::or(labels()), MORE);
                }
                it.answers = vec![Reply::open()];
            }
            return;
        };
        it.tells = Tells::Asks;
        it.what = may(q.wants.as_ref().filter(|_| q.window.is_none()).and_then(|it| it.tool), &card.title);
        it.runs = !command.trim().is_empty();
        // Nobody says yes to what they did not see all of.
        if whole(command) && (it.runs || q.window.is_some()) {
            it.more = command.trim_end().into();
            it.answers = answers.collect();
            let yes = |it: &Reply| matches!(it.does, Act::Press(Press::Answer(_, _, Answer::Allow)));
            it.answers.iter_mut().for_each(|it| it.main = yes(it));
        } else {
            it.more = cut(command, COMMAND);
            it.answers = vec![Reply { main: true, ..Reply::open() }];
        }
    }

    fn decides_on(&self, it: &mut Notice, of: &Decision, card: &Card) {
        let final_one = |b: &&Button| match &b.does {
            Press::Decide(id, n) => self.way(*id, *n).is_none_or(|does| *does == Does::Final),
            Press::Check(_) | Press::Look(_) | Press::Give(_) => false,
            _ => true,
        };
        it.more = if it.tells == Tells::Limit { String::new() } else { cut(&of.why, MORE) };
        if it.tells == Tells::Limit {
            it.what = match of.until.filter(|until| *until > self.now()) {
                Some(until) => format!("{} until {}", words::AT_ITS_LIMIT, self.at_the_wall(until)),
                None => words::AT_ITS_LIMIT.into(),
            };
        }
        // What cannot be taken back wants to be read first.
        let mild: Vec<_> =
            card.answers.iter().filter(|it| !final_one(it) && it.words != words::of_choice(words::LEAVE_IT)).collect();
        let fits = |it: &&&Button| it.words.chars().count() <= ANSWER;
        it.answers = match &mild[..] {
            [one, two]
                if it.tells == Tells::Question && card.answers.len() == 2 && [one, two].iter().all(|it| fits(it)) =>
            {
                vec![Reply::from(*one), Reply::from(*two)]
            }
            all => {
                let likely = all.iter().find(|it| it.main).or(all.first()).filter(|it| fits(it));
                likely.map(|it| Reply::from(*it)).into_iter().chain([Reply::open()]).collect()
            }
        };
        if it.tells != Tells::Question
            && let Some(first) = it.answers.first_mut()
        {
            first.main = true;
        }
    }
}
