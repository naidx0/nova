//! What the person typed and what they asked to be done. Each thing has a slip: its draft, and every act about it that
//! has no answer yet. A slip is on the disk before its acts go out, and an act leaves it only with its answer.
//! Until then what was asked is laid over what the host said, so it shows at once.

use crate::services::asked;
use crate::{
    Desk, HERE, Out, Reach, Show,
    by_hand::ByHand,
    chat::{Chat, State, Typed},
    control,
    drafts::Known,
    fork,
    list::Project,
    places::{Strip, View},
    plans, routines,
    row::Is,
    servers, words,
};
use nova_model::{
    AHEAD, ALONG, Act, ActId, AgentInfo, AgentMay, Answer, AskId, Body, Came, Copying, Decided, Decision, DecisionId,
    Do, DoBatch, DoControl, DoWaiting, Fares, How, Item, ItemId, JustHere, Kind, Lasting, Mark, Memory, MemoryId, Ms,
    NoCode, Outcome, Pick, Profile, Rights, Row, STOP_WAITS, Said, Sent, Soon, Thing, ThingId, Up, Who, Work,
    Workspace, WorkspaceId,
    changes::DoChanges,
    files,
    parts::Back,
    plans::DoPlan,
    rooms::{AGENT, Chosen},
    tools::{HELPER, NAMED, ROUTINE, helpers_in, is_for},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use nova_model::waiting::Held;

/// A thread was sent before anyone knew which workspaces there are.
pub(crate) const NOWHERE: WorkspaceId = WorkspaceId(Uuid::nil());
/// So often a computer hears that somebody still writes.
const SOON: Ms = 30_000;

/// What the person wrote on lines of a change. The agent reads it below their next words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LineNote {
    pub path: String,
    /// The part of the change that the lines are in, and their places there: the first and the last.
    pub part: String,
    pub from: u32,
    pub to: u32,
    /// Where they are and what they said when it was written, for an agent that has changed them since.
    pub lines: String,
    pub words: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Slip {
    pub text: String,
    pub files: Vec<String>,
    /// Those of them that lie on the other computer already: `Desk::lies_there`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub there: Vec<String>,
    /// What was named with `@` since the box was empty. It goes along as long as it stands in the words.
    pub named: Vec<String>,
    /// Who and what was taken from the list of a room, and where it stands in the words.
    pub chosen: Vec<Chosen>,
    pub notes: Vec<LineNote>,
    /// The words as the hand of the person left them, letter by letter since the box was empty. Whatever else puts words into
    /// the box makes them others than these. It is on no disk.
    #[serde(skip)]
    pub hand: String,
    /// Which of them they put there themselves, whatever stands around it.
    #[serde(skip)]
    pub by_hand: ByHand,
    /// What the agent's program guessed, and stood there as the first letter came.
    #[serde(skip)]
    pub guess: Option<String>,
    /// A word was offered since the box was empty, and whether one was taken.
    #[serde(skip)]
    pub word: Option<bool>,
    /// Chosen for the next message. Else the thread's own.
    pub pick: Option<Pick>,
    /// A pick restored with unsent words is not a choice for another message.
    pub picked: bool,
    /// Where the thread is to be made, when the person chose that.
    pub project: Option<WorkspaceId>,
    /// Into which group it goes then.
    pub group: Option<String>,
    /// What its agent may do from its first word on, when that is not as on its computer.
    pub rights: Option<Rights>,
    pub known: Known,
    pub acts: Vec<Sending>,
    /// What is filled into the cards of its answers and not sent: in which answer, which card of that, and what the window
    /// wrote down of it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cards: Vec<(ItemId, usize, String)>,
    /// Only on the disk: what is typed in a message that waits while its computer does not hear of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edit: Option<crate::waits::Edit>,
    /// Which computer it is for. Written down as its id, or as its road when it was never there yet.
    #[serde(skip)]
    pub h: usize,
}

/// The numbers of an answer that the person changed are kept beside its cards, as if they were this one.
pub const IN_NUMBERS: usize = 1_000;

/// What was given to a card and came back, as it was sent. The window reads it among what is filled into that card, and puts
/// it into the fields as soon as it draws them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CameBack {
    pub words: String,
    pub files: Vec<String>,
}

impl CameBack {
    /// As a card of an answer holds it.
    pub fn in_card(&self) -> String {
        serde_json::json!({ "came": self }).to_string()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Sending {
    /// They go out in this order, whatever they are about.
    pub seq: u64,
    pub id: ActId,
    pub act: Act,
    pub at: Ms,
    /// No override for an existing thread. Even after reopening, a later choice must not fill it in.
    #[serde(default)]
    follows: bool,
    /// The host's answer was no, and these are words of the person that must not be lost with it.
    pub no: Option<String>,
    /// Words and files of a message being taken back, kept here in case its talk is not open when the answer comes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<(String, Vec<String>)>,
    /// And whom one chose in them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub back_chosen: Vec<Chosen>,
    /// The link has it. It says it again by itself after a break.
    #[serde(skip)]
    pub said: bool,
    /// A link had it once, also one that is gone or that of a program that ended. So its computer may have it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left: bool,
    /// The host did it. It shows from here until what the host says about it has come: see `settle_acts`.
    #[serde(skip)]
    pub done: bool,
}

impl Sending {
    fn needs_pick(&self) -> bool {
        !self.follows && matches!(self.act, Act::Say { pick: None, .. })
    }

    fn change(&self) -> bool {
        !self.done
            && matches!(
                self.act,
                Act::Rename { .. }
                    | Act::Move { .. }
                    | Act::Group { .. }
                    | Act::Pin { .. }
                    | Act::RightsHere { .. }
                    | Act::DropLasting(_)
                    | Act::Settle { .. }
                    | Act::Goal { .. }
                    | Act::Nick { .. }
                    | Act::Face { .. }
                    | Act::Tidy { .. }
                    | Act::Panels { .. }
                    | Act::Heads { .. }
                    | Act::Board { .. }
                    | Act::Names { .. }
                    | Act::Resumes { .. }
                    | Act::Renews { .. }
                    | Act::Browses { .. }
                    | Act::AgentMay { .. }
            )
    }
}

impl Slip {
    fn can_restore_pick(&self, at: usize) -> bool {
        // Retrying a refused Say gives it a new sequence in its old slot.
        let seq = self.acts[at].seq;
        self.pick.is_none()
            && !self.acts.iter().any(|s| s.seq > seq && matches!(s.act, Act::Say { .. } | Act::SendAgainWith { .. }))
    }

    pub(crate) fn waits(&self) -> impl Iterator<Item = &Sending> {
        self.acts.iter().filter(|s| s.no.is_none())
    }

    pub fn has_words(&self) -> bool {
        !self.is_empty() || self.acts.iter().any(|s| s.no.is_some())
    }

    /// Another device's unchanged draft can outlive the cached list of sessions.
    pub(crate) fn needs_rescue(&self) -> bool {
        let local = !self.acts.is_empty() || !self.files.is_empty() || !self.notes.is_empty();
        self.has_words() && (local || !self.known.follows(&self.text))
    }

    /// Nothing in it could be sent.
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.files.is_empty() && self.notes.is_empty()
    }

    pub fn waits_to_go(&self) -> bool {
        self.waits().any(|s| !s.said && matches!(s.act, Act::Say { .. }))
    }

    /// The program ended while a message was being changed that its computer did not know of. The words are in the box, and
    /// one that never left goes nowhere without them.
    pub(crate) fn edit_in_box(&mut self, named: &[String]) {
        let Some(it) = self.edit.take() else { return };
        self.acts.retain(|s| s.left || !matches!(s.act, Act::Say { item, .. } if item == it.item));
        self.give_back(&it.words.text, &it.words.files, named, &it.chosen);
    }

    /// Puts words back into the box, before what is typed there now. What they name with `@` is none that was attached.
    fn give_back(&mut self, text: &str, files: &[String], named: &[String], chosen: &[Chosen]) {
        let files: Vec<_> = files.iter().filter(|it| !it.starts_with(HELPER)).cloned().collect();
        if text.is_empty() && files.is_empty() {
            return;
        }
        let stands =
            |it: &str| it.match_indices(['/', '\\']).any(|(at, _)| text.contains(&format!("@{}", &it[at + 1..])));
        let (named, files): (Vec<_>, Vec<_>) =
            files.into_iter().partition(|it| if it.starts_with(NAMED) { named.contains(it) } else { stands(it) });
        self.named.extend(named);
        let was = std::mem::take(&mut self.text);
        self.text = if was.trim().is_empty() { text.into() } else { format!("{text}\n\n{was}") };
        let front = self.text.len() - was.len();
        nova_model::rooms::moves(&mut self.chosen, &was, &self.text, Some(front));
        self.chosen.splice(0..0, chosen.iter().filter(|it| it.ends(text).is_some()).cloned());
        self.files.splice(0..0, files);
    }
}

/// An act about a computer itself rather than a row on it.
pub(crate) fn for_host(act: &Act) -> bool {
    matches!(act, Act::Rights(_) | Act::Account(_) | Act::Program { .. } | Act::Clear | Act::Door(_) | Act::SignOuts(_))
}

/// Worth nothing later, so it is never written down: it goes out now or not at all.
pub(crate) fn passes(act: &Act) -> bool {
    act.stops()
        || act.starts()
        || matches!(
            act,
            Act::Seen { .. } | Act::KeepJob { .. } | Act::Shorten { .. } | Act::NameAnew { .. } | Act::Know(_)
        )
}

/// What the window says by itself. Nobody misses it, so nobody hears that it did not go.
pub(crate) fn is_quiet(act: &Act) -> bool {
    matches!(act, Act::Seen { .. } | Act::Know(_))
}

/// Work begins with it in a session that rests.
fn begins(act: &Act) -> bool {
    matches!(act, Act::Say { .. } | Act::SendAgain { .. } | Act::SendAgainWith { .. } | Act::Switch { .. })
}

/// The message or question in a thread that an act is about.
fn item_of(act: &Act) -> Option<ItemId> {
    match act {
        Act::Say { item, .. }
        | Act::TakeBack { item }
        | Act::SendAgain { item }
        | Act::SendAgainWith { item, .. }
        | Act::SendNow { item } => Some(*item),
        Act::Answer { ask, .. } => Some(ItemId(ask.0)),
        _ => None,
    }
}

/// What a row will be when the host has done this.
fn apply(act: &Act, row: Option<Row>, at: Ms) -> Option<Row> {
    match act {
        Act::Control(it) => return control::apply(it, row, at),
        Act::Server(it) => return servers::apply(it, row),
        Act::Routine(it) => return routines::apply(it, row, at),
        Act::Plan(it) => return plans::apply(it, row, at),
        _ => {}
    }
    let mut row = match (act, row) {
        (_, Some(row)) => row,
        (Act::MakeWorkspace { id, name, folder }, None) => {
            return Some(Row::Workspace(Workspace::new(*id, name.clone(), folder.clone(), at)));
        }
        (Act::Remember { id, text, folder, at: when }, None) => {
            let (text, folder) = (text.trim().into(), folder.clone());
            return Some(Row::Memory(Memory::new(*id, text, folder, None, when.unwrap_or(at))));
        }
        (Act::Recall(it) | Act::Know(it), None) => return Some(Row::Memory((**it).clone())),
        (Act::Make { id, workspace, kind, name }, None) => {
            let usual = if let Kind::Thread { .. } = kind { words::NEW_THREAD } else { words::kind(kind) };
            let name = name.clone().unwrap_or_else(|| usual.into());
            return Some(Row::Thing(Thing::new(*id, *workspace, kind.clone(), name, at)));
        }
        (_, None) => return None,
    };
    match (act, &mut row) {
        (Act::Forget { at: when, .. }, Row::Memory(it)) if !it.accepts(*when, "") => {}
        (Act::Forget { at: when, .. }, Row::Memory(it)) if it.folder.is_none() => {
            *it = it.forgotten(when.unwrap_or(at))
        }
        (Act::Delete { .. } | Act::Forget { .. }, _) => return None,
        (Act::Know(new), Row::Memory(it)) if new.after(it) => it.clone_from(new),
        (Act::Remember { text, folder, at: when, .. }, Row::Memory(it)) if it.accepts(*when, text.trim()) => {
            (it.text, it.folder, it.came) = (text.trim().into(), folder.clone(), Came::Here);
            it.changed = when.unwrap_or_else(|| it.next_change(at));
        }
        (Act::RenameWorkspace { name, .. }, Row::Workspace(space)) => space.name = name.trim().into(),
        (Act::CloseWorkspace { closed, .. }, Row::Workspace(space)) => space.closed = *closed,
        (Act::SwitchSkill { skill, on, .. }, Row::Workspace(space)) => _ = space.switch_skill(skill, *on),
        (Act::Rename { name, .. }, Row::Thing(thing)) => thing.name = name.trim().into(),
        (Act::Move { workspace, .. }, Row::Thing(thing)) => thing.workspace = *workspace,
        (Act::Group { group, .. }, Row::Thing(thing)) => thing.group.clone_from(group),
        (Act::Face { face, .. }, Row::Thing(thing)) => thing.face.clone_from(face),
        (Act::Tidy { tidy, .. }, Row::Thing(thing)) => thing.tidy = Some(*tidy),
        (Act::Panels { panels, .. }, Row::Thing(thing)) => thing.panels = Some(panels.clone()),
        (Act::Heads { heads, .. }, Row::Thing(thing)) => thing.heads = Some(heads.clone()),
        (Act::Board { board, .. }, Row::Thing(thing)) => thing.board = Some(*board),
        (Act::Names { on, .. }, Row::Thing(thing)) => thing.unnamed = !on,
        (Act::Resumes { on, .. }, Row::Thing(thing)) => thing.stays = !on,
        (Act::Renews { on, .. }, Row::Thing(thing)) => thing.renews = *on,
        (Act::Browses { by, .. }, Row::Thing(thing)) => thing.browser = *by,
        (Act::Nick { nick, .. }, Row::Thing(thing)) => thing.nick = (!nick.is_empty()).then(|| nick.clone()),
        // What counted on its computer then it says itself. Until it does, what was pressed last counts.
        (Act::RightsHere { rights, .. }, Row::Thing(thing)) => {
            thing.rights = rights.map(|rights| JustHere { rights, over: Rights::Reads });
        }
        (Act::AgentMay { agent, rights, .. }, Row::Thing(thing)) => {
            thing.differs.retain(|it| it.agent != *agent);
            let may = |rights| AgentMay { agent: agent.clone(), may: JustHere { rights, over: Rights::Reads } };
            thing.differs.extend(rights.map(may));
        }
        (Act::DropLasting(it), Row::Thing(thing)) => thing.lasting.retain(|one| one != it),
        (Act::Pin { pinned, .. }, Row::Thing(thing)) => thing.pinned = *pinned,
        (Act::Pick { pick, .. }, Row::Thing(Thing { kind: Kind::Thread { pick: usual }, .. })) => {
            *usual = Some(pick.clone());
        }
        (
            Act::Switch { pick, .. } | Act::SendAgainWith { pick, .. },
            Row::Thing(Thing { kind: Kind::Thread { pick: usual }, .. }),
        ) => {
            *usual = Some(pick.clone());
        }
        (Act::Disallow { .. }, Row::Thing(thing)) => thing.allowed = false,
        // Whether its title becomes its name, the computer knows.
        (Act::Went { url, .. }, Row::Thing(Thing { kind: Kind::Page { url: at, .. }, .. })) => at.clone_from(url),
        (Act::Settle { settled, at: pressed, .. }, Row::Thing(thing)) => {
            thing.pressed(*settled, Thing::pressed_at(*pressed, at))
        }
        (Act::Seen { .. }, Row::Thing(thing)) => thing.read(true),
        (Act::With { to, .. }, Row::Thing(thing)) => thing.with = *to,
        // Something of it may still run: then the computer says no.
        (Act::Copy { take: true, .. }, Row::Thing(Thing { background: Some(_), .. })) => {}
        (Act::Copy { take, .. }, Row::Thing(Thing { copy: Some(it), .. }))
            if it.is == Copying::There || !take && it.undoes() =>
        {
            let out = if it.undoes() { Copying::Returns } else { Copying::Thrown };
            (it.is, it.stuck) = (if *take { Copying::Goes(Who::Me) } else { out }, None);
        }
        (Act::Later { until, .. }, Row::Thing(thing)) if thing.mark == Mark::Asks => thing.times.later = *until,
        (Act::InCopy { .. }, Row::Thing(thing)) => fork::apply(act, thing),
        (Act::Say { text, files, pick, .. }, Row::Thing(thing)) => {
            fork::apply(act, thing);
            thing.settled = false;
            thing.touched = thing.touched.max(at);
            thing.moment = thing.moment.max(Some(at));
            if thing.name == words::NEW_THREAD {
                thing.called_after(text, files);
            }
            if let (Kind::Thread { pick: usual }, Some(pick)) = (&mut thing.kind, pick) {
                *usual = Some(pick.clone());
            }
        }
        (Act::Answer { .. }, Row::Thing(thing)) if thing.mark == Mark::Asks => {
            thing.mark = Mark::Working { work: Work::Think };
        }
        (Act::Decide { choice, asked, .. }, Row::Decision(it)) if it.state == Decided::Open => {
            // One that is another question by now stands there again: the host refuses that press.
            if let Some(choice) = it.meant(choice, *asked) {
                it.state = Decided::Chosen { choice, at };
            }
        }
        (Act::Waiting { does, .. }, Row::Thing(it)) => match does {
            DoWaiting::Order { items } => it.waiting.order.clone_from(items),
            DoWaiting::Hold { item, by, draft } if it.waiting.held.as_ref().is_none_or(|it| it.by == *by) => {
                let (draft, done, read) = (draft.clone(), false, false);
                let kept = it.waiting.held.as_ref().filter(|it| it.item == *item).and_then(|it| it.agreed().cloned());
                it.waiting.held = Some(Box::new(Held { item: *item, by: *by, at, draft, done, read, was: None, kept }));
            }
            DoWaiting::Keep { item, by, .. } | DoWaiting::LetGo { item, by } => {
                it.waiting.held.take_if(|it| it.item == *item && it.by == *by);
            }
            _ => {}
        },
        (Act::Undo { .. }, Row::Decision(it)) if it.can_undo() => it.state = Decided::Open,
        _ => {}
    }
    Some(row)
}

impl Desk {
    // The person types.

    /// One more letter by hand, or one less. All that comes into the box in another way is `typed`, and never learned.
    pub fn typed_by_hand(&mut self, thing: ThingId, text: &str) {
        self.typed_by_hand_at(thing, text, None);
    }

    pub fn typed_by_hand_at(&mut self, thing: ThingId, text: &str, caret: Option<usize>) {
        let by_hand = self.slips.get(&thing.0).is_none_or(|it| it.text.is_empty() || it.text == it.hand);
        self.writes(thing, text, caret, true);
        self.slip(thing).hand = if by_hand { text.into() } else { String::new() };
    }

    pub fn typed(&mut self, thing: ThingId, text: &str) {
        self.typed_at(thing, text, None);
    }

    /// The window of this desk shows what an agent asks in a card, so what was given to one comes back into it. On a phone it
    /// comes into the box, as all words do.
    pub fn draws_cards(&mut self) {
        self.draws_cards = true;
    }

    /// What is filled into the cards of this answer and not sent: which card, and what the window wrote down of it.
    pub fn in_cards(&self, thing: ThingId, item: ItemId) -> impl Iterator<Item = (usize, &str)> {
        let all = self.slips.get(&thing.0).into_iter().flat_map(|it| &it.cards);
        all.filter(move |it| it.0 == item).map(|it| (it.1, it.2.as_str()))
    }

    /// It is kept as the words in the box are, and is none of them. None: it went out.
    pub fn fills_card(&mut self, thing: ThingId, item: ItemId, nth: usize, is: Option<String>) {
        if self.in_cards(thing, item).find(|it| it.0 == nth).map(|it| it.1) == is.as_deref() {
            return;
        }
        let cards = &mut self.slip(thing).cards;
        cards.retain(|it| (it.0, it.1) != (item, nth));
        cards.extend(is.map(|is| (item, nth, is)));
        // The round arrow of an empty box is not white beside the button there.
        if nth == IN_NUMBERS {
            self.show(Show::Box(thing));
        }
    }

    /// The same from a box, which knows where the caret stood after it.
    pub fn typed_at(&mut self, thing: ThingId, text: &str, caret: Option<usize>) {
        self.writes(thing, text, caret, false);
    }

    fn writes(&mut self, thing: ThingId, text: &str, caret: Option<usize>, by_hand: bool) {
        self.begins_to_type(thing);
        self.uses(thing);
        self.hands_are_here();
        self.escape_over(Some(thing));
        let new = self.thing(thing).is_none();
        let answers: Vec<_> =
            self.questions(thing).iter().flat_map(|q| q.choices).map(|it| it.label.to_lowercase()).collect();
        // So is a yes or a no in words, to what it asks leave for.
        let was = self.slips.get(&thing.0).map_or("", |it| &*it.text);
        let means = self.questions(self.who_asks(thing)).first().is_some_and(|q| q.means(was) != q.means(text));
        let begins = self.slips.get(&thing.0).is_none_or(|it| it.text.is_empty()) && !text.is_empty();
        let guess = begins.then(|| self.guess_seen(thing));
        let slip = self.slip(thing);
        if let Some(guess) = guess {
            slip.guess = guess;
        }
        // Below the box of a new tab stands what Enter does with these words.
        let ways = new && slip.text != text;
        // The button sends or it does not. The letters themselves the window has already.
        let empty = text.trim().is_empty();
        let sends = slip.text.trim().is_empty() != empty;
        if sends && empty {
            slip.known.cleared();
        }
        // A link to a service that could help has a line over the box.
        let link = asked(&slip.text) != asked(text);
        // An answer is given by its number or its name, of more than nine also by its first letters, and that shows.
        let gives = |text: &str| {
            let text = text.trim().to_lowercase();
            let begins = |it: &String| *it == text || answers.len() > 9 && it.starts_with(&text);
            text.parse::<u8>().is_ok() || !text.is_empty() && answers.iter().any(begins)
        };
        let gives = gives(&slip.text) || gives(text);
        // The plate says which time it understood.
        let plate = slip.files.iter().any(|it| it == ROUTINE);
        nova_model::rooms::moves(&mut slip.chosen, &slip.text, text, caret);
        // A draft that a box shows again is nobody's writing.
        let writes = slip.text != text;
        slip.by_hand.changes(&slip.text, text, by_hand);
        slip.text = text.into();
        if link || ways || gives || means || sends || plate {
            self.show(Show::Box(thing));
        }
        if writes {
            self.soon(thing);
        }
        self.ask_names(thing);
        if new && text.is_empty() {
            self.is_free_again(thing);
        }
    }

    /// The files that go with the next message.
    pub fn attach(&mut self, thing: ThingId, files: Vec<String>) {
        let slip = self.slip(thing);
        slip.there.retain(|it| files.contains(it));
        let was = std::mem::replace(&mut slip.files, files);
        if slip.files.iter().any(|it| !was.contains(it)) {
            self.soon(thing);
        }
        self.show(Show::Box(thing));
    }

    /// All that is written on lines of what this thread changed. It goes with the next message.
    pub fn write_on(&mut self, thing: ThingId, notes: Vec<LineNote>) {
        self.slip(thing).notes = notes;
        self.show(Show::Box(thing));
    }

    pub fn notes(&self, thing: ThingId) -> &[LineNote] {
        self.slips.get(&thing.0).map_or(&[], |s| &s.notes)
    }

    /// Who answers the next message here, and nowhere else.
    pub fn pick(&mut self, thing: ThingId, pick: Pick) {
        // A message went before anybody could answer it: this says who does on this computer.
        if self.slips.get(&thing.0).is_some_and(|s| s.waits().any(Sending::needs_pick)) {
            self.first_pick(self.host_for(thing), &pick);
        }
        self.stays(thing, &pick);
        let slip = self.slip(thing);
        slip.pick = Some(pick);
        slip.picked = true;
        // In a session a draft can lie there from before.
        if self.thing(thing).is_none() || self.soon.as_ref().is_some_and(|(_, it, _)| it.thing == thing) {
            self.soon(thing);
        }
        // The box says who answers, and so do the tabs and the list.
        [Show::Box(thing), Show::Tabs].into_iter().for_each(|it| self.show(it));
    }

    /// Somebody writes in a tab without a thread, or in a session: the agent that would answer there starts now, so that it
    /// is ready for the message. The computer hears it again as long as they write, and ends the program when it hears
    /// nothing more. Whether the one of a session has gone at all only the computer knows.
    pub(crate) fn soon(&mut self, thing: ThingId) {
        if self.slips.get(&thing.0).is_none_or(|s| s.text.trim().is_empty() && s.files.is_empty()) {
            return;
        }
        let Some((h, next)) = self.becomes(thing) else {
            if self.soon.as_ref().is_some_and(|(_, it, _)| it.thing == thing) {
                self.not_soon();
            }
            return;
        };
        match &self.soon {
            Some((at, it, when)) if *at == h && *it == next && self.now - when < SOON => return,
            Some((at, ..)) if *at != h => self.not_soon(),
            _ => {}
        }
        self.tell(h, Up::Soon(Some(next.clone())));
        self.soon = Some((h, next, self.now));
    }

    pub(crate) fn not_soon(&mut self) {
        if let Some((h, ..)) = self.soon.take() {
            self.tell(h, Up::Soon(None));
        }
    }

    /// The thread that this tab is, or becomes when somebody presses Enter now, and on which computer.
    fn becomes(&self, thing: ThingId) -> Option<(usize, Soon)> {
        let text = &self.slips.get(&thing.0)?.text;
        if let Some(it) = self.thing(thing).filter(|_| self.follows_thread(thing)) {
            let free = matches!(it.kind, Kind::Thread { .. }) && !matches!(it.mark, Mark::Working { .. });
            let h = self.host_of(thing.0).filter(|h| free && self.hosts[*h].reach == Reach::Here)?;
            return Some((h, Soon { thing, workspace: it.workspace, pick: self.pick_of(thing)? }));
        }
        let new = self.places.tab_of(View::New(thing)).is_some() && !self.rows.contains_key(&thing.0);
        if !new || self.is_for_page(thing) || words::address(text).is_some() {
            return None;
        }
        let workspace = self.project_of(thing).or_else(|| self.usual_space(self.host_for(thing)))?;
        let h = self.host_of(workspace.0).filter(|h| self.hosts[*h].reach == Reach::Here)?;
        Some((h, Soon { thing, workspace, pick: self.pick_of(thing)? }))
    }

    /// Another window may have changed the thread since its row arrived here.
    fn follows_thread(&self, thing: ThingId) -> bool {
        self.thing(thing).is_some_and(|it| matches!(it.kind, Kind::Thread { pick: Some(_) } | Kind::Room))
    }

    fn message_pick(&self, thing: ThingId) -> Option<Pick> {
        if self.follows_thread(thing) { self.slips.get(&thing.0)?.pick.clone() } else { self.pick_of(thing) }
    }

    /// Sends what is in the box. Without `how` it goes into the turn that runs, if one does.
    pub fn send(&mut self, thing: ThingId, how: Option<How>) {
        // It went on elsewhere. What was still typed stays to be copied, for nobody takes it here.
        if self.is_left(thing) {
            return;
        }
        if self.slips.get(&thing.0).is_none_or(Slip::is_empty) || !self.letters_ready(thing, how.clone()) {
            return;
        }
        self.keep_tab(View::Thing(thing));
        self.past_open_cards(thing);
        let pick = self.message_pick(thing);
        let mut behind = None;
        if self.places.holds(View::New(thing)) && !self.rows.contains_key(&thing.0) {
            // Among the pages everything typed is for a page.
            let web = self.is_for_page(thing);
            let page = |s: &Slip| words::address(&s.text).or_else(|| self.search(&s.text).filter(|_| web));
            let slip = self.slips.get(&thing.0).filter(|s| s.files.is_empty());
            if let Some(why) = slip.filter(|_| web).and_then(|s| words::no_file(&s.text)) {
                return self.say_note(&why);
            }
            let typed = slip.and_then(page);
            if let Some((url, name)) = typed {
                return self.start(thing, Kind::Page { url, profile: Profile::Mine }, &name);
            }
            // What a computer that is away has not heard of is in no list: there its own tab says that it is coming.
            let stays = self.stays_new.take() == Some(thing) && !self.away(self.host_for(thing));
            behind = self.slips.get(&thing.0).filter(|_| stays).cloned();
            let name = self.named_by_letters(thing);
            if !self.begin(thing, Kind::Thread { pick: pick.clone() }, name) {
                return;
            }
        }
        // It is that thread's own now.
        self.soon.take_if(|(_, it, _)| it.thing == thing);
        let Some((h, _)) = self.thing_or_made(thing) else { return };
        if self.is_nova(thing) {
            self.back_read();
        }
        self.reads_no_more(thing);
        let item = ItemId(self.luck.id(self.now));
        let named = self.slips.get(&thing.0).map(|slip| self.named(thing, &slip.text)).unwrap_or_default();
        self.draft_sent(thing);
        self.learns_from(thing);
        let slip = self.slip(thing);
        let (guess, word, says) = (slip.guess.take(), slip.word.take(), slip.text.clone());
        let by_hand = slip.by_hand.leaves(&says, guess.as_deref());
        self.guess_was(guess, &says);
        word.into_iter().for_each(|taken| self.words_were(taken));
        let slip = self.slip(thing);
        slip.hand.clear();
        slip.named.clear();
        slip.there.clear();
        let (mut text, mut files) = (std::mem::take(&mut slip.text), std::mem::take(&mut slip.files));
        let mut chosen = std::mem::take(&mut slip.chosen);
        chosen.retain(|it| it.ends(&text).is_some());
        let new = named.into_iter().map(|it| it.1).filter(|it| !files.contains(it));
        files.extend(new.collect::<std::collections::BTreeSet<_>>());
        for note in std::mem::take(&mut slip.notes) {
            let before = if text.trim().is_empty() { String::new() } else { format!("{}\n\n", text.trim_end()) };
            text = format!("{before}{}\n{}", note.lines, note.words.trim());
        }
        slip.pick = None;
        slip.picked = false;
        // A drawing in it may have got another name since.
        for file in &mut files {
            if let Some(now) = self.moved(thing, file).and_then(|it| it.kind.file()) {
                *file = now;
            }
        }
        self.letters_go(thing, &mut files);
        // Also when nothing runs as far as this window knows: the engine may be at the message before this one.
        let how = how.unwrap_or(How::Now);
        if how == How::Now {
            self.goes_in(thing, item);
        }
        // What waits elsewhere for somebody who answers goes to this one, too.
        if pick.as_ref().is_some_and(|it| self.first_pick(h, it)) {
            self.agents_in(h);
        }
        if let Some(pick) = pick.as_ref().or(self.pick_of(thing).as_ref()) {
            self.has_used(thing, pick);
        }
        self.act_on(h, thing.0, Act::Say { thing, item, text, files, pick, how, chosen, by_hand });
        if let Some(was) = behind {
            self.leaves_empty(thing, was);
        }
    }

    /// What is sent from this new tab begins behind it (`stays`), or in it, as it does without a word.
    pub fn begins_behind(&mut self, thing: ThingId, stays: bool) {
        self.stays_new = stays.then_some(thing);
    }

    /// The session goes on behind an empty new tab, which stands where its own would, with its project.
    fn leaves_empty(&mut self, thing: ThingId, was: Slip) {
        let new = ThingId(self.luck.id(self.now));
        let slip = self.slip(new);
        (slip.h, slip.project, slip.group) = (was.h, was.project, was.group);
        self.places.becomes(View::Thing(thing), View::New(new));
        self.stale = true;
    }

    /// The person is done with what the agent waited for. What stands in the box stays there.
    pub fn go_on(&mut self, thing: ThingId, words: &str) {
        self.generated(thing, words, vec![], false);
    }

    /// `waits`: also while a turn runs that would take it.
    fn generated(&mut self, thing: ThingId, words: &str, files: Vec<String>, waits: bool) {
        let Some((h, busy)) = self.thing_or_made(thing) else { return };
        self.reads_no_more(thing);
        let item = ItemId(self.luck.id(self.now));
        let pick = self.message_pick(thing);
        let how = if busy && !waits { How::KeepDraftNow } else { How::KeepDraftNext };
        self.act_on(
            h,
            thing.0,
            Act::Say { thing, item, text: words.into(), files, pick, how, chosen: vec![], by_hand: vec![] },
        );
    }

    /// The host of a thread and whether it works, also when it is only about to be made.
    fn thing_or_made(&self, thing: ThingId) -> Option<(usize, bool)> {
        if let Some(it) = self.thing(thing) {
            return Some((self.host_of(thing.0)?, it.busy()));
        }
        // Its tab is open and its computer has not said yet what is there.
        let tab = self.places.holds(View::Thing(thing));
        self.slips.get(&thing.0).filter(|_| tab).map(|s| (s.h, false))
    }

    /// The empty page becomes this thing. False when there is no computer for it.
    fn begin(&mut self, thing: ThingId, kind: Kind, name: Option<String>) -> bool {
        let Some((h, space)) = self.space_for(thing) else { return false };
        let strip =
            if matches!(kind, Kind::Page { .. }) && kind.file().is_none() { Strip::Browser } else { Strip::Agent };
        let tool = matches!(kind, Kind::Page { .. } | Kind::Terminal { .. });
        self.note(h, thing.0, Act::Make { id: thing, workspace: space, kind, name });
        if let Some(group) = self.slip(thing).group.take().filter(|_| !tool) {
            self.note(h, thing.0, Act::Group { id: thing, group: Some(group) });
        }
        if let Some(rights) = self.slip(thing).rights.take().filter(|_| !tool) {
            self.note(h, thing.0, Act::RightsHere { thing, rights: Some(rights) });
        }
        self.places.begun(thing, Some(strip));
        if let Some(to) = self.beside_whom(thing).filter(|_| tool) {
            self.note(h, thing.0, Act::With { id: thing, to: Some(to) });
        }
        true
    }

    /// The empty page becomes a page, a terminal, a room or a drawing. What was typed there was its address or command.
    pub fn start(&mut self, thing: ThingId, kind: Kind, name: &str) {
        if self.places.holds(View::New(thing)) && self.begin(thing, kind, Some(name.into())) {
            let slip = self.slip(thing);
            slip.text.clear();
            slip.chosen.clear();
            let h = slip.h;
            self.send_off(h, thing.0);
        }
    }

    /// A file belongs to the computer that resolved it. Nova has no project to pass on, so choose
    /// the workspace there before the new tab can inherit one from another computer.
    pub(crate) fn start_from(&mut self, from: ThingId, new: ThingId, kind: Kind, name: &str) {
        if kind.file().is_some() {
            let there = self.lies_on(from).filter(|h| self.host_of(from.0) != Some(*h));
            let there = there.map(|h| self.usual_space(h).map(|space| (h, space)));
            let Some((h, space)) = there.unwrap_or_else(|| self.space_for(from)) else { return };
            let slip = self.slip(new);
            (slip.h, slip.project) = (h, Some(space));
        } else if let Some(space) = self.project_of(from) {
            self.choose_project(new, space);
        }
        self.start(new, kind, name);
    }

    /// A page that another page opened, in the same project and with the same sign-ins: behind it among the tools, or a
    /// tab of its own. `behind`: the person stays where they are. So does who is not in the page that opens it: its agent
    /// pressed there, or they went on to another session before it came.
    pub fn page_from(&mut self, opener: ThingId, url: String, name: &str, behind: bool) -> Option<ThingId> {
        let Some(Kind::Page { profile, .. }) = self.thing(opener).map(|t| &t.kind) else { return None };
        let (kind, project, front) = (Kind::Page { url, profile: *profile }, self.project_of(opener), self.front());
        let in_side = |id| {
            self.places.tab_of(View::Thing(id)).and_then(|t| Some(!t.tools(t.pane_of(View::Thing(id))?).is_empty()))
        };
        let side = in_side(opener);
        let talk = self.carrier(opener).filter(|it| side.is_none() && !self.is_nova(*it));
        // The agent can keep working after its tab closed. Keep the new page with it without reopening the tab.
        if let Some(owner) = talk.filter(|it| in_side(*it).is_none()) {
            let h = self.host_of(opener.0)?;
            let workspace = project.or_else(|| self.usual_space(h))?;
            let id = ThingId(self.luck.id(self.now));
            self.note(h, id.0, Act::Make { id, workspace, kind, name: Some(name.into()) });
            self.act_on(h, id.0, Act::With { id, to: Some(owner) });
            return Some(id);
        }
        let stays = behind || front != View::Thing(opener);
        let new = if let Some(from) = talk.or((side == Some(true)).then_some(opener)) {
            if stays {
                let new = ThingId(self.luck.id(self.now));
                self.stale = true;
                self.stand_beside(from, View::New(new), false);
                self.start_from(from, new, kind, name);
                return Some(new);
            }
            self.start_beside(from, kind, name)
        } else {
            let new = self.new_tab(Strip::Browser);
            project.into_iter().for_each(|it| self.choose_project(new, it));
            self.start(new, kind, name);
            self.places.stands_beside(View::Thing(new), View::Thing(opener));
            // As in every browser it is in the group of the page that it came from.
            if let Some(it) = self.bundle_of(opener) {
                self.carries(new, Some(&it));
            }
            new
        };
        // The Inbox stands in no tab.
        if stays && !self.places.find(front) {
            self.places.control();
        }
        Some(new)
    }

    /// What is to run in this new tab is for this computer, also where the session beside it is on another one.
    pub fn stays_here(&mut self, thing: ThingId) {
        let home = self.home();
        // With another one somebody could answer there in the meantime, and it would go away.
        let fixed = self.host_of(thing.0).is_some() || self.project_chosen(thing).is_some();
        if self.host_for(thing) != home || !fixed && self.hosts.len() > 1 {
            self.choose_computer(thing, home);
        }
    }

    /// The project a new thread is made in, when it is not to be that of the tab it came from.
    pub fn choose_project(&mut self, thing: ThingId, project: WorkspaceId) {
        let h = self.host_of(project.0).filter(|h| *h != self.host_for(thing));
        let carry = h.is_some_and(|h| {
            let own = self.slips.get(&thing.0).and_then(|s| s.pick.as_ref());
            own.is_some_and(|p| crate::models::offered(&self.hosts[h].agents, p))
        });
        let slip = self.slip(thing);
        slip.project = Some(project);
        if let Some(h) = h {
            slip.h = h;
            if !carry {
                slip.pick = None;
                slip.picked = false;
            }
            if self.choosing.as_ref().is_some_and(|c| c.thing == thing) {
                self.choose_model(thing)
            }
        }
        self.soon(thing);
        self.show(Show::Box(thing));
    }

    /// The group of the person that a new thread goes into.
    pub fn choose_group(&mut self, thing: ThingId, group: Option<String>) {
        self.slip(thing).group = group;
        self.soon(thing);
    }

    /// The group of the person that they stand in: that of the session in front, and in an empty tab the one that they
    /// came from.
    pub fn group_here(&self) -> Option<String> {
        let front = self.front();
        if let View::New(new) = front {
            let chosen = self.slips.get(&new.0).and_then(|it| it.group.clone());
            return chosen.or_else(|| self.places.tab_of(front)?.group.clone());
        }
        self.thing(front.thing()?)?.group.clone()
    }

    /// The project that a new thread is made in: what was chosen or where the person came from, or the first one of its
    /// computer. Nothing: that has none yet. The box says it, so nobody else decides it.
    pub(crate) fn begins_in(&self, thing: ThingId) -> Option<WorkspaceId> {
        let all = self.all_listed();
        let there = |s: &WorkspaceId| self.rows.contains_key(&s.0) || !all;
        self.project_of(thing).filter(there).or_else(|| self.usual_space(self.host_for(thing)))
    }

    /// Where a new thread goes, and on which computer. Before a computer has said what is there, that can be nowhere yet.
    pub(crate) fn space_for(&mut self, thing: ThingId) -> Option<(usize, WorkspaceId)> {
        let first = self.host_for(thing);
        let listed = self.hosts.get(first)?.listed();
        match self.begins_in(thing) {
            Some(space) => Some((self.host_of(space.0).unwrap_or(first), space)),
            None if listed => Some((first, self.make_project(first, words::FIRST_SPACE, None))),
            None => Some((first, NOWHERE)),
        }
    }

    /// The first project of a computer.
    pub(crate) fn usual_space(&self, h: usize) -> Option<WorkspaceId> {
        let its = self.all::<Workspace>().filter(|(space, at)| *at == h && !space.closed);
        its.map(|(space, _)| (space.made, space.id)).min().map(|(_, id)| id)
    }

    /// What is missing now is nowhere, as far as anyone can tell today.
    fn all_listed(&self) -> bool {
        self.hosts.iter().all(|h| h.listed() || h.reach == Reach::Away)
    }

    /// What is missing now is gone.
    fn all_known(&self) -> bool {
        self.all_listed() && self.hosts.iter().all(|h| h.known() || h.road.is_none())
    }

    /// A list is there. New threads that waited for one go to the computer that has their workspace. When none has it,
    /// they get the first one of the computer they are on, or a new one.
    pub(crate) fn list_in(&mut self) {
        let all = self.all_listed();
        let made = |s: &Sending| if let Act::Make { workspace, .. } = s.act { Some(workspace) } else { None };
        let new = self.slips.iter().filter_map(|(about, s)| Some((*about, s.h, s.acts.iter().find_map(made)?)));
        for (about, h, space) in new.collect::<Vec<_>>() {
            let (h, space) = match self.space(space).map(|it| it.1) {
                Some(at) if at == h => continue,
                Some(at) => (at, space),
                None if self.hosts[h].listed() && (all || space == NOWHERE) => {
                    // Also one that was made for the thread before.
                    (h, self.usual_space(h).unwrap_or_else(|| self.make_project(h, words::FIRST_SPACE, None)))
                }
                None => continue,
            };
            let Some(slip) = self.slips.get_mut(&about) else { continue };
            slip.h = h;
            for sending in &mut slip.acts {
                // Behind the workspace, also when all of it is said again another time.
                self.seq += 1;
                sending.seq = self.seq;
                if let Act::Make { workspace, .. } = &mut sending.act {
                    *workspace = space;
                }
            }
            self.keep_slip(about, true);
            self.overlay(about);
        }
        (0..self.hosts.len()).for_each(|h| self.hand_over(h));
    }

    /// Takes a message back before it is answered. What never left here goes back into the box.
    pub fn take_back(&mut self, thing: ThingId, item: ItemId) {
        let here = self.never_said(thing, item);
        let Some((at, slip)) = here.zip(self.slips.get_mut(&thing.0)) else {
            let back = self
                .chat(thing)
                .and_then(|c| c.item(item))
                .and_then(|it| match &it.body {
                    Body::Said(said) if !matches!(said.by, Who::Agent(_)) => {
                        Some((said.text.clone(), said.files.clone(), said.chosen.clone()))
                    }
                    _ => None,
                })
                .or_else(|| {
                    self.slips.get(&thing.0)?.acts.iter().find_map(|s| match &s.act {
                        Act::Say { item: i, text, files, chosen, .. } if *i == item => {
                            Some((words::said_with(text).0.into(), files.clone(), chosen.clone()))
                        }
                        _ => None,
                    })
                });
            let Some(h) = self.host_of(thing.0) else { return };
            self.note(h, thing.0, Act::TakeBack { item });
            if let Some(last) = self.slips.get_mut(&thing.0).and_then(|s| s.acts.last_mut()) {
                last.back = back.map(|(text, files, chosen)| {
                    last.back_chosen = chosen;
                    (text, files)
                });
            }
            self.send_off(h, thing.0);
            self.touch(thing, Some(item));
            return;
        };
        let back = slip.acts.remove(at);
        self.acts.remove(&back.id);
        if let Act::Say { text, files, pick, chosen, .. } = &back.act {
            if slip.pick.is_none() {
                slip.pick.clone_from(pick);
                slip.picked = false;
            }
            self.back_to((thing, item), words::said_with(text).0, files, chosen);
        }
        self.keep_slip(thing.0, true);
        self.overlay(thing.0);
        self.show(Show::Box(thing));
    }

    /// Its computer has not heard of it: which of the acts on its slip it is.
    pub(crate) fn never_said(&self, thing: ThingId, item: ItemId) -> Option<usize> {
        let says = |s: &Sending| matches!(s.act, Act::Say { item: i, .. } if i == item) && (s.no.is_some() || !s.left);
        self.slips.get(&thing.0)?.acts.iter().position(says)
    }

    /// The new words of this message.
    pub(crate) fn back_in_box(&mut self, thing: ThingId, item: ItemId, words: &nova_model::waiting::Words) {
        let (text, files) = (&*words.text, &*words.files);
        let (named, chosen) = (self.names_in(text, files), self.chosen_in(thing, item, text));
        self.slip(thing).give_back(text, files, &named, &chosen);
        self.lies_there(thing, files);
        self.keep_slip(thing.0, true);
        self.show(Show::Box(thing));
    }

    /// Whom one chose in this message, where they stand in the words that it has now.
    pub(crate) fn chosen_in(&self, thing: ThingId, item: ItemId, now: &str) -> Vec<Chosen> {
        let chat = self.chat(thing);
        let it = chat.and_then(|chat| chat.typed_here(item).map(|it| &it.item).or_else(|| chat.item(item)));
        let Some(Body::Said(said)) = it.map(|it| &it.body) else { return vec![] };
        let mut chosen = said.chosen.clone();
        nova_model::rooms::moves(&mut chosen, &said.text, now, None);
        chosen
    }

    /// These were wanted back while their agent had them. Now that one has said which of them it read.
    pub(crate) fn came_back(&mut self, mut items: Vec<Item>) {
        // All at once, so that they stand in the box in the order they were said.
        if items.iter().any(is_there) {
            return;
        }
        items.sort_by_key(|it| std::cmp::Reverse(it.n));
        items.iter().for_each(|it| self.one_came_back(it));
    }

    fn one_came_back(&mut self, item: &Item) {
        let Body::Said(said) = &item.body else { return };
        // At the end of a turn that is so for a moment.
        if said.sent == Sent::Unsure {
            return;
        }
        self.wants_back.remove(&item.id);
        match said.sent {
            Sent::Taken if !said.left_out => {
                if !self.stopping(item.thing) {
                    self.say_note(words::HAS_READ);
                }
            }
            Sent::TakenBack | Sent::Taken if self.is_removed(item.thing, item.id) => {}
            Sent::TakenBack | Sent::Taken => {
                self.back_to((item.thing, item.id), &said.text, &said.files, &said.chosen);
                self.keep_slip(item.thing.0, true);
            }
            _ => {}
        }
    }

    /// Of these the ones that the words name with `@`. All others are chips.
    pub(crate) fn names_in(&self, text: &str, files: &[String]) -> Vec<String> {
        self.named_in(text, files.iter()).into_iter().map(|it| it.1).collect()
    }

    /// Words that were taken back go where they were written: the card of an answer, the box of the session, that of the
    /// helper they are for, or where one tells several.
    fn back_to(&mut self, (thing, item): (ThingId, ItemId), said: &str, files: &[String], chosen: &[Chosen]) {
        if self.draws_cards
            && let Some(back) = Back::read(said)
            && let Some((row, nth)) = self
                .form_of(thing, item, &back)
                .map(|it| (it.0, it.1))
                .or_else(|| Some((self.sums_of(thing, item, &back)?, IN_NUMBERS)))
        {
            // It is written down here, because the card can stand where nobody drew it. "Not now" gave nothing to it.
            if !back.not_now {
                let came = CameBack { words: said.into(), files: files.to_vec() };
                self.fills_card(thing, row.item, nth, Some(came.in_card()));
            }
            return;
        }
        let Some((names, _)) = nova_model::to_helpers(said) else {
            let named = self.names_in(said, files);
            self.slip(thing).give_back(said, files, &named, chosen);
            return self.lies_there(thing, files);
        };
        let text = nova_model::own_words(said);
        // A press on "Try again" has no words.
        if text.is_empty() {
            return;
        }
        let to: Vec<_> =
            helpers_in(files).filter(|id| self.thing(*id).is_some_and(|t| t.inside && t.from == Some(thing))).collect();
        // Nobody is led away from another talk, because the answer can come late.
        let seen = self.tab().is_some_and(|tab| tab.views().contains(&View::Thing(thing)));
        match to[..] {
            _ if to.len() < names.len() => self.back_for(thing, &names, text),
            [one] => {
                self.slip(one).give_back(text, &[], &[], &[]);
                self.keep_slip(one.0, true);
                self.show(Show::Box(one));
                if seen {
                    self.show(Show::Back { of: thing, to, words: String::new() });
                }
            }
            _ if seen => self.show(Show::Back { of: thing, to, words: text.into() }),
            _ => self.back_for(thing, &names, text),
        }
    }

    /// Where nobody can tell several they stand in the box of the session, with whom they are for.
    pub fn back_for(&mut self, thing: ThingId, names: &[&str], words: &str) {
        self.slip(thing).give_back(&format!("To {}: {words}", names.join(", ")), &[], &[], &[]);
        self.keep_slip(thing.0, true);
        self.show(Show::Box(thing));
    }

    /// "Send again": the host said no, or it is not sure that the agent got it.
    pub fn send_again(&mut self, thing: ThingId, item: ItemId) {
        let refused = |s: &&mut Sending| matches!(s.act, Act::Say { item: i, .. } if i == item) && s.no.is_some();
        let (id, seq) = (ActId(self.luck.id(self.now)), self.next_seq());
        let slip = self.slips.get_mut(&thing.0);
        let Some((h, it, chosen, picked)) =
            slip.and_then(|s| Some((s.h, s.acts.iter_mut().find(refused)?, &s.pick, &mut s.picked)))
        else {
            if !self.is_guest(thing)
                && let Some(slip) = self.slips.get_mut(&thing.0)
            {
                if slip.waits().any(|s| matches!(s.act, Act::SendAgainWith { item: i, .. } if i == item)) {
                    return;
                }
                if slip.picked
                    && let Some(pick) = slip.pick.take()
                {
                    slip.picked = false;
                    return self.act(thing.0, Act::SendAgainWith { item, pick });
                }
            }
            return self.act(thing.0, Act::SendAgain { item });
        };
        if let (Some(chosen), Act::Say { pick, .. }) = (chosen, &mut it.act) {
            *pick = Some(chosen.clone());
            *picked = false;
        }
        self.acts.remove(&it.id);
        (it.id, it.seq, it.no, it.said, it.left) = (id, seq, None, false, false);
        self.acts.insert(id, thing.0);
        self.send_off(h, thing.0);
    }

    /// Its computer can be asked now. Until then nobody could bring anything of it again.
    pub fn reaches(&self, thing: ThingId) -> bool {
        self.host_of(thing.0).is_some_and(|h| self.hosts[h].reach == Reach::Here)
    }

    pub(crate) fn out_of_reach(&self, thing: ThingId) -> bool {
        self.host_of(thing.0).is_none_or(|h| self.away(h))
    }

    /// While the line to its computer is being made, a Stop waits for that as a message does.
    pub(crate) fn stops_here(&mut self, thing: ThingId) -> bool {
        let away = self.out_of_reach(thing);
        if away {
            self.say_note(&words::no_stop(self.away_from(thing)));
        }
        !away
    }

    /// What starts something waits for the line in the same way, and not for a computer that is away.
    pub(crate) fn starts_here(&mut self, thing: ThingId) -> bool {
        let away = self.out_of_reach(thing);
        if away {
            self.say_note(&words::no_change(self.away_from(thing)));
        }
        !away
    }

    /// What does not wait for the line either.
    pub(crate) fn only_now(&mut self, thing: ThingId) -> bool {
        let here = self.reaches(thing);
        if !here {
            let who = if self.out_of_reach(thing) { self.away_from(thing) } else { words::COMPUTER_SILENT };
            self.say_note(&words::no_change(who));
        }
        here
    }

    /// It says so at once, however long the program takes. What waits there comes back, and these are the messages.
    pub(crate) fn says_stopping(&mut self, thing: ThingId) -> Vec<ItemId> {
        let with = self.all_back(thing);
        // A command that it waits for ends without an end in the talk.
        if self.thing(thing).is_some_and(Thing::busy) {
            let end = self.chat(thing).and_then(Chat::last_end);
            self.stopped.insert(thing, (end, self.now, false));
        }
        with
    }

    /// The same was pressed and has not left yet. One is enough.
    pub(crate) fn waits_already(&self, about: Uuid, act: &Act) -> bool {
        let same = |it: &Act| it == act || act.halts().is_some_and(|of| it.halts() == Some(of));
        self.slips.get(&about).is_some_and(|slip| slip.acts.iter().any(|it| !it.said && same(&it.act)))
    }

    /// Whoever works there has not heard of this Stop yet.
    pub(crate) fn stop_waits(&self, thing: ThingId) -> bool {
        let with_others = |it: &Sending| {
            !it.said && matches!(&it.act, Act::Batch { does: DoBatch::Stop, things, .. } if things.contains(&thing))
        };
        self.waits_already(thing.0, &Act::Stop { thing })
            || self.slips.values().any(|it| it.acts.iter().any(with_others))
    }

    /// The press on Stop for the work that this session shows, or for the one that begins with what is on its way there.
    pub(crate) fn halt(&self, thing: ThingId, now: bool) -> Act {
        let Some(it) = self.thing(thing) else { return if now { Act::End { thing } } else { Act::Stop { thing } } };
        let slip = self.slips.get(&thing.0);
        let next = !it.busy() && slip.is_some_and(|it| it.acts.iter().any(|it| it.no.is_none() && begins(&it.act)));
        match (it.halt(now), next) {
            (Act::Halt { thing, task, now, with }, true) => {
                Act::Halt { thing, task: task.saturating_add(1), now, with }
            }
            (act, _) => act,
        }
    }

    /// Every Stop and every start without an answer, and until when it counts: the line is not there, what goes before it has
    /// no answer, or it left just as the line broke. The link lets it go at the same time.
    fn stops_waiting(&self) -> impl Iterator<Item = (Uuid, ActId, Ms)> {
        self.slips.iter().flat_map(|(about, slip)| {
            let mine = slip.acts.iter().filter(|it| !it.done && (it.act.stops() || it.act.starts()));
            mine.map(move |it| (*about, it.id, it.at + STOP_WAITS))
        })
    }

    pub(crate) fn stops_due(&self) -> Option<Ms> {
        self.stops_waiting().map(|it| it.2).min()
    }

    /// Nobody heard them in time: they go nowhere, and the person hears that.
    pub(crate) fn give_up_stops(&mut self) {
        let late: Vec<_> = self.stops_waiting().filter(|it| it.2 <= self.now).collect();
        let (mut says, mut left) = (vec![], vec![]);
        for (about, id, _) in late {
            self.acts.remove(&id);
            let Some(slip) = self.slips.get_mut(&about) else { continue };
            let Some(at) = slip.acts.iter().position(|it| it.id == id) else { continue };
            let (late, h) = (slip.acts.remove(at), slip.h);
            let things = match &late.act {
                Act::Batch { things, .. } => things.clone(),
                act => act.halts().filter(|(_, now)| !now).map(|it| it.0).into_iter().collect(),
            };
            for thing in things {
                self.stopped.remove(&thing);
                self.stays_in_turn(thing, late.at);
                self.show(Show::Box(thing));
            }
            self.typing.insert(about);
            self.overlay(about);
            self.touch(ThingId(about), item_of(&late.act));
            self.show(Show::Box(ThingId(about)));
            // Its computer may have done it.
            if late.left {
                left.push(self.not_heard(h, about, late.act, true));
                continue;
            }
            let knows = self.away(h) || self.hosts[h].road.as_deref() == Some(HERE);
            let who = if knows { self.who_is_away(h) } else { words::COMPUTER_SILENT };
            let says_so = if late.act.starts() { words::no_start(who) } else { words::no_stop(who) };
            // The one that waits stands there as before, with what one can do for it.
            if late.act.starts() {
                self.shows_who_waits();
            }
            if !says.contains(&says_so) {
                says.push(says_so);
            }
        }
        says.iter().for_each(|it| self.say_note(it));
        self.says_missed(left);
    }

    /// Nothing was stopped, so what the same press took back is not taken back either.
    fn stays_in_turn(&mut self, thing: ThingId, pressed: Ms) {
        let Some(slip) = self.slips.get_mut(&thing.0) else { return };
        let mut stays = vec![];
        slip.acts.retain(|it| {
            let Act::TakeBack { item } = it.act else { return true };
            let with = !it.said && it.at == pressed;
            if with {
                stays.push((it.id, item));
            }
            !with
        });
        for (id, item) in stays {
            self.acts.remove(&id);
            self.removed.retain(|it| it.1 != item);
            self.touch(thing, Some(item));
        }
    }

    /// "Send now": what waits for the turn goes into it, or that is stopped for it.
    pub fn send_now(&mut self, thing: ThingId, item: ItemId) {
        let act = Act::SendNow { item };
        if self.stops_here(thing) && !self.waits_already(thing.0, &act) {
            self.sent_as_it_was(thing, item);
            self.goes_in(thing, item);
            self.act(thing.0, act);
        }
    }

    /// Ends one command that runs, in the turn (`Command`) or behind it (`Helper::runs`).
    pub fn stop_call(&mut self, thing: ThingId, call: ItemId) {
        let act = Act::StopCall { thing, call };
        if self.stops_here(thing) && !self.waits_already(thing.0, &act) {
            self.act(thing.0, act);
        }
    }

    /// What a helper changed in its own copy goes into the project, or away with the copy, or out of the project again.
    pub fn take_copy(&mut self, thing: ThingId, take: bool) {
        self.act(thing.0, Act::Copy { thing, take });
    }

    pub fn stop(&mut self, thing: ThingId) {
        if !self.stops_here(thing) {
            return;
        }
        // Within the program of its session it is a call there.
        if let Some(from) = self.thing(thing).filter(|t| t.inside).map(|t| t.from) {
            if let (Some(from), Some(call)) = (from, self.stops_helper(thing)) {
                self.stop_call(from, call);
            }
            return;
        }
        // One press is enough. It says so at once, however long the program takes.
        if !self.stopping(thing) && !self.stop_waits(thing) {
            let took = self.says_stopping(thing);
            let mut act = self.halt(thing, false);
            if let Act::Halt { with, .. } = &mut act {
                *with = took;
            }
            self.act(thing.0, act);
            self.show(Show::Box(thing));
        }
    }

    /// It did not stop: its program ends, and the talk stays.
    pub fn end_now(&mut self, thing: ThingId) {
        let act = self.halt(thing, true);
        if self.stopping(thing) && !self.waits_already(thing.0, &act) {
            self.act(thing.0, act);
        }
    }

    /// Whether its agent can shorten the talk when it is told to. Nova does that by itself, and nobody sees it.
    pub fn shortens(&self, thing: ThingId) -> bool {
        if self.is_nova(thing) {
            return false;
        }
        let here = self.host_of(thing.0).is_some_and(|h| self.hosts[h].reach == Reach::Here);
        let Some(it) = self.thing(thing).filter(|it| here && it.fill.is_some()) else { return false };
        let Kind::Thread { pick: Some(pick) } = &it.kind else { return false };
        let can = |agents: &[AgentInfo]| agents.iter().any(|agent| agent.name == pick.agent && agent.can.shorten);
        self.agents(thing).is_some_and(can)
    }

    /// Whether a press on "Compact memory" would do something: its agent can, it rests, and something is in its memory.
    pub fn can_shorten(&self, thing: ThingId) -> bool {
        self.shortens(thing) && self.thing(thing).is_some_and(|it| !it.busy())
    }

    /// Its agent names it once more.
    pub fn name_anew(&mut self, id: ThingId) {
        if self.only_now(id) {
            self.act(id.0, Act::NameAnew { id });
        }
    }

    pub fn shorten(&mut self, thing: ThingId) {
        if self.can_shorten(thing) {
            self.act(thing.0, Act::Shorten { thing });
        }
    }

    pub fn answer(&mut self, thing: ThingId, ask: AskId, answer: Answer) {
        if self.questions(thing).iter().any(|q| q.id == ask) {
            self.act(thing.0, Act::Answer { ask, answer });
        }
    }

    /// Own words are an answer to every question. A yes that is written out is one. Else, where a program takes only what it
    /// offers, they are a no, and then what to do instead.
    pub fn answer_in_words(&mut self, thing: ThingId, ask: AskId, words: &str) {
        let all = self.questions(thing);
        let Some(q) = all.iter().find(|q| q.id == ask) else { return };
        let (free, means, signs_in) = (q.free, q.means(words), q.signs_in);
        if let Some(answer) = means {
            return self.act(thing.0, Act::Answer { ask, answer });
        }
        let answer = if free { Answer::Words(words.into()) } else { Answer::Deny };
        // That no holds until they write something new, and this is none.
        if signs_in {
            self.say(thing, words);
        }
        self.act(thing.0, Act::Answer { ask, answer });
        if !free && !signs_in {
            self.say(thing, words);
        }
    }

    /// As if it was typed into the box of this talk. What stands there half written stays.
    pub fn say(&mut self, thing: ThingId, words: &str) {
        if self.thing(thing).is_some_and(|t| t.inside) {
            self.hands_on(&[thing], words);
            return;
        }
        if words.trim().is_empty() {
            return;
        }
        let named = self.slips.get(&thing.0).into_iter().flat_map(|it| it.named.iter().rev());
        let files: std::collections::BTreeSet<_> = self.named_in(words, named).into_iter().map(|it| it.1).collect();
        self.generated(thing, words, files.into_iter().collect(), false);
    }

    /// What the person gave to a part of an answer that asked for it. In a room only who is called hears it, so its agent is.
    pub fn say_back(&mut self, thing: ThingId, words: &str, files: Vec<String>) {
        let called = self.company(thing).map(|_| format!("@{AGENT} {words}"));
        let words = called.as_deref().unwrap_or(words);
        if files.is_empty() { self.say(thing, words) } else { self.generated(thing, words, files, false) }
    }

    /// What stands in the box of a helper that hears only its session goes there. A session that stands still until this
    /// helper is done could not pass it on, so there it waits and can be taken back. Says whether the session has it now.
    pub fn tell_helper(&mut self, helper: ThingId) -> bool {
        let text = self.paper(helper).text.trim().to_owned();
        if text.is_empty() || self.thing(helper).and_then(|t| self.thing(t.from?)).is_none() {
            return false;
        }
        self.typed(helper, "");
        let has = self.hands_on(&[helper], &text);
        self.show(Show::Box(helper));
        has
    }

    /// What its own page offers for one that did not get to its end. Who was set aside can start again all the same. Within the
    /// program of its session it stands over no box after the next message, so there its page has all that one can do for it.
    /// Nothing once that session was told to start it again.
    pub fn next_of(&self, helper: ThingId) -> &'static [&'static str] {
        let from = self.thing(helper).filter(|it| it.inside).and_then(|it| it.from);
        let told = |from| self.chat(from).is_some_and(|it| it.told_to_start(&format!("{HELPER}{helper}")));
        if from.is_some_and(told) {
            &[]
        } else if self.is_set_aside(helper) {
            &[crate::START_AGAIN]
        } else {
            from.and_then(|from| Some(self.helper(helper)?.next(from))).unwrap_or_default()
        }
    }

    /// One goes on without this one, and its page stays where it stands.
    pub fn go_without(&mut self, helper: ThingId) {
        self.press_settle(helper, true);
    }

    /// Whether its own page has a way on for it.
    pub fn can_start_again(&self, helper: ThingId) -> bool {
        !self.next_of(helper).is_empty()
    }

    /// Who did not get to its end tries again.
    pub fn again(&mut self, helper: ThingId) {
        let Some(t) = self.thing(helper) else { return };
        let failed = t.fares(self.now) != Fares::Stopped { failed: false };
        match t.from.filter(|_| t.inside) {
            // Its session sends another one, so this one is decided.
            Some(from) => {
                let files = vec![format!("{HELPER}{helper}")];
                self.generated(from, &nova_model::starts_again(&t.name, failed), files, false);
                self.press_settle(helper, true);
            }
            None => self.go_on(helper, if failed { words::GO_ON_HELPER } else { words::LETS_GO_ON }),
        }
    }

    /// The same to several, each of whom hears it once. Those within the program of a session share one message to it.
    pub fn say_to_all(&mut self, all: &[ThingId], words: &str) {
        let (inside, own): (Vec<_>, Vec<_>) = all.iter().partition(|id| self.thing(**id).is_some_and(|t| t.inside));
        own.into_iter().for_each(|id: ThingId| self.say(id, words));
        self.hands_on(&inside, words);
    }

    /// Gives it to the sessions of these. Whether they have it now, and need not get to their end first.
    fn hands_on(&mut self, helpers: &[ThingId], text: &str) -> bool {
        // Those of one session that work, and those that are done, in the order they were chosen in.
        type Named = Vec<(ThingId, String)>;
        let mut all: Vec<((ThingId, bool), Named)> = vec![];
        // One that hears it by itself has a message of its own, and nobody stands in between.
        let (own, helpers): (Vec<_>, Vec<_>) = helpers.iter().partition(|id| self.hears_itself(**id, text));
        for id in &own {
            let Some((from, name)) = self.thing(*id).and_then(|t| Some((t.from?, t.name.clone()))) else { continue };
            let files = vec![format!("{HELPER}{id}")];
            self.generated(from, &nova_model::for_helpers(&[&name], true, text), files, false);
        }
        for t in helpers.iter().filter_map(|id| self.thing(*id)) {
            let Some(from) = t.from else { continue };
            let (key, one) = ((from, t.busy()), (t.id, t.name.clone()));
            match all.iter_mut().find(|it| it.0 == key) {
                Some(it) => it.1.push(one),
                None => all.push((key, vec![one])),
            }
        }
        let mut now = !all.is_empty() || !own.is_empty();
        for ((from, works), all) in all {
            let waits = works && self.chat(from).is_some_and(|it| all.iter().any(|(id, _)| it.stands_still_for(*id)));
            let names: Vec<_> = all.iter().map(|(_, name)| name.as_str()).collect();
            let files = all.iter().map(|(id, _)| format!("{HELPER}{id}")).collect();
            self.generated(from, &nova_model::for_helpers(&names, works, text), files, waits);
            now &= !waits;
        }
        now
    }

    /// Its program takes words to this helper alone while it works. What could be a command there goes through its session.
    pub fn hears_itself(&self, helper: ThingId, text: &str) -> bool {
        let of = |t: &Thing| {
            let Kind::Thread { pick: Some(pick) } = &t.kind else { return None };
            let agent = nova_model::of_account(&pick.agent).0;
            Some(self.agents(t.from?)?.iter().any(|it| it.name == agent && it.can.tells_helper))
        };
        let t = self.thing(helper).filter(|t| t.inside && t.busy());
        !text.trim_start().starts_with('/') && t.and_then(of).unwrap_or_default()
    }

    /// The words that wait until this helper is done, with the messages of its session that have them.
    pub fn waits_to_be_told(&self, helper: ThingId) -> Vec<(ItemId, String)> {
        let of = |t: &Thing| Some((self.chat(t.from.filter(|_| t.inside)?)?, t.clone()));
        let Some((chat, helper)) = self.thing(helper).and_then(of) else { return vec![] };
        let words = |it: &Item| match &it.body {
            Body::Said(said) if said.sent == Sent::Waiting => nova_model::passes_on(&said.text)
                .filter(|it| is_for(&said.files, &it.0, &helper))
                .map(|(_, text)| (it.id, text.into())),
            _ => None,
        };
        chat.items().filter_map(words).collect()
    }

    /// What its agent may do, for this session alone. The same as without it: it follows that again.
    pub fn let_here(&mut self, thing: ThingId, rights: Rights) {
        let own = Some(rights).filter(|it| self.usual_rights(thing) != Some(*it));
        if self.thing(thing).is_some() {
            return self.act(thing.0, Act::RightsHere { thing, rights: own });
        }
        self.slip(thing).rights = own;
        self.keep_slip(thing.0, true);
        self.show(Show::Box(thing));
    }

    /// What the person allowed for always and for every session, on each of their computers.
    pub fn lasting(&self) -> Vec<(usize, &Lasting)> {
        let of = |at: usize| self.hosts[at].nova.and_then(|id| self.thing(id)).map_or(&[][..], |it| &it.lasting);
        self.own_computers().into_iter().flat_map(|(at, _)| of(at).iter().map(move |it| (at, it))).collect()
    }

    pub fn drop_lasting(&mut self, at: usize, it: &Lasting) {
        if let Some(nova) = self.hosts[at].nova {
            self.act(nova.0, Act::DropLasting(it.clone()));
            self.show(Show::Control);
        }
    }

    /// What was allowed for always in it is asked again.
    pub fn disallow(&mut self, thing: ThingId) {
        self.act(thing.0, Act::Disallow { thing });
    }

    pub fn decide(&mut self, decision: DecisionId, choice: u32) {
        let news = self.decision(decision).is_some_and(Decision::came_in);
        for one in self.everywhere(decision) {
            // What came in at another computer, too, is only seen there: nothing goes out twice.
            let choice = if news && one != decision { 0 } else { choice };
            if let Some(act) = self.decision(one).and_then(|it| it.press(choice)) {
                self.act(one.0, act);
            }
        }
    }

    /// An agent looks at it in this project, and at the next one that is called so without asking.
    pub fn look_in(&mut self, decision: DecisionId, workspace: WorkspaceId) {
        for one in self.everywhere(decision).into_iter().filter(|it| *it != decision) {
            if let Some(act) = self.decision(one).and_then(|it| it.press(0)) {
                self.act(one.0, act);
            }
        }
        self.act(decision.0, Act::Control(DoControl::LookIn { decision, workspace }));
    }

    pub fn undo(&mut self, decision: DecisionId) {
        for decision in self.everywhere(decision) {
            self.act(decision.0, Act::Undo { decision });
        }
    }

    /// `computer` is its place in `computers`.
    pub fn make_project(&mut self, computer: usize, name: &str, folder: Option<String>) -> WorkspaceId {
        let id = WorkspaceId(self.luck.id(self.now));
        self.act_on(computer, id.0, Act::MakeWorkspace { id, name: name.into(), folder });
        id
    }

    /// The project of this folder. A new one when there is none.
    pub fn project_for(&mut self, computer: usize, folder: String) -> WorkspaceId {
        let there = self.project_in(computer, &folder).map(|p| p.id);
        let name = files::names(&folder).next().unwrap_or(&folder).to_owned();
        there.unwrap_or_else(|| self.make_project(computer, &name, Some(folder)))
    }

    pub fn rename_project(&mut self, id: WorkspaceId, name: &str) {
        self.folder_called(id, name);
        self.act(id.0, Act::RenameWorkspace { id, name: name.into() });
    }

    /// It is not offered any more. Its threads stay. A new one for which it was chosen has no choice any more.
    pub fn close_project(&mut self, id: WorkspaceId, closed: bool) {
        self.act(id.0, Act::CloseWorkspace { id, closed });
        let chose = |it: &(&Uuid, &Slip)| closed && it.1.project == Some(id) && !self.rows.contains_key(it.0);
        for about in self.slips.iter().filter(chose).map(|it| ThingId(*it.0)).collect::<Vec<_>>() {
            self.slip(about).project = None;
            self.soon(about);
            self.show(Show::Box(about));
        }
    }

    /// Writes a sentence down that later threads get to see: those in this folder, or all. `computer` is its place in
    /// `computers`.
    pub fn remember(&mut self, computer: usize, text: &str, folder: Option<String>) -> MemoryId {
        let id = MemoryId(self.luck.id(self.now));
        self.act_on_sentence(computer, id, Act::Remember { id, text: text.into(), folder, at: Some(self.now) });
        id
    }

    /// Other words for a sentence. Without words it is forgotten. One from outside counts from now on, also with the same.
    pub fn reword(&mut self, id: MemoryId, text: &str) {
        let Some((h, it)) = self.sentence(id) else { return };
        let (text, folder) = (text.trim().to_owned(), it.folder.clone());
        if text.is_empty() {
            self.forget_memory(id);
        } else if text != it.text || !it.counts() {
            let at = Some(it.next_change(self.now));
            self.act_on_sentence(h, id, Act::Remember { id, text, folder, at });
        }
    }

    /// What they wrote to be remembered and an engine did not take, each once.
    pub fn takes_not_known(&mut self) -> Vec<(MemoryId, String)> {
        std::mem::take(&mut self.not_known)
    }

    pub fn has_not_known(&self) -> bool {
        !self.not_known.is_empty()
    }

    pub fn memory_of(&self, id: MemoryId) -> Option<&Memory> {
        self.sentence(id).map(|it| it.1)
    }

    pub fn forget_memory(&mut self, id: MemoryId) {
        if let Some((h, it)) = self.sentence(id) {
            self.act_on_sentence(h, id, Act::Forget { id, at: Some(it.next_change(self.now)) });
        }
    }

    /// Takes that back: it is there as it was, under another name, because what is gone stays gone.
    pub fn recall(&mut self, computer: usize, it: Memory) -> MemoryId {
        let id = MemoryId(self.luck.id(self.now));
        self.act_on_sentence(computer, id, Act::Recall(Box::new(Memory { id, was: Some(it.id), ..it })));
        id
    }

    /// The new thread on this empty page is to be on that computer, in its usual project.
    pub fn choose_computer(&mut self, thing: ThingId, computer: usize) {
        let space = match self.usual_space(computer) {
            Some(space) => space,
            None if self.hosts[computer].listed() => self.make_project(computer, words::FIRST_SPACE, None),
            None => return self.say_note(&words::not_known(&self.hosts[computer].called)),
        };
        self.choose_project(thing, space);
    }

    pub fn rename(&mut self, id: ThingId, name: &str) {
        self.act(id.0, Act::Rename { id, name: name.into() });
    }

    /// On top of its group, or back among the others. What somebody else shares lives with them, and only they sort it.
    pub fn pin(&mut self, id: ThingId, pinned: bool) {
        if !self.host_of(id.0).is_some_and(|h| self.hosts[h].room()) {
            self.act(id.0, Act::Pin { id, pinned });
            self.groups.put.insert(id);
            if pinned {
                self.keep_tab(View::Thing(id));
            }
            self.stale = true;
        }
    }

    /// A page is at another address now, or has another title. After a restart, and in another window, it opens there.
    pub fn went(&mut self, id: ThingId, url: &str, title: &str) {
        let is = |t: &Thing| matches!(&t.kind, Kind::Page { url: at, .. } if at != url || t.name != title);
        if self.thing(id).is_some_and(is) {
            // Of the places it was at while its computer is away, only the last one counts.
            if let Some(slip) = self.slips.get_mut(&id.0) {
                slip.acts.retain(|s| s.said || !matches!(s.act, Act::Went { .. }));
            }
            self.act(id.0, Act::Went { id, url: url.into(), title: title.into() });
        }
    }

    /// Into another project on the same computer.
    pub fn move_to(&mut self, id: ThingId, workspace: WorkspaceId) {
        // Every thing lives on one computer.
        if self.host_of(id.0) == self.host_of(workspace.0) {
            self.act(id.0, Act::Move { id, workspace });
        }
    }

    /// Its folder goes on in another branch.
    pub fn switch_branch(&mut self, id: ThingId, name: String) {
        self.act(id.0, Act::Changes(DoChanges::Switch { thing: id, name }));
    }

    /// The projects on the computer where it is.
    pub fn projects_near(&self, id: ThingId) -> Vec<Project<'_>> {
        let near = |it: &Project| self.host_of(id.0).is_none_or(|h| self.host_of(it.id.0) == Some(h));
        self.projects().into_iter().filter(near).collect()
    }

    /// Into the project of the folder that its agent works in, which is made when there is none.
    pub fn move_to_its_work(&mut self, id: ThingId) {
        let folder = self.thing(id).and_then(|it| it.works.clone());
        if let Some((h, folder)) = self.host_of(id.0).zip(folder) {
            let project = self.project_for(h, folder);
            self.move_to(id, project);
        }
    }

    /// The person is done with it, or not after all. It leaves its tab, with its terminals and the pages its agent opened.
    /// Nothing ends and nothing is deleted.
    pub fn settle(&mut self, id: ThingId, settled: bool) {
        if self.is_nova(id) {
            return;
        }
        // What the person opened and has in a tab is theirs, and not what this session needed.
        let own = |t: &Thing| {
            settled
                && !t.settled
                && t.from.is_none()
                && matches!(&t.kind, Kind::Page { url, .. } if !url.is_empty())
                && self.places.tab_of(View::Thing(t.id)).is_some()
        };
        let own: Vec<_> = self.rows.kin(id).filter(|t| self.parent(t) == Some(id) && own(t)).map(|t| t.id).collect();
        let its = |t: &Thing| self.parent(t) == Some(id) && !own.contains(&t.id);
        let mut things: Vec<_> = self.rows.kin(id).filter(|t| settled && !t.settled && its(t)).map(|t| t.id).collect();
        // Also what was put away before and came back with a tab: alone it would stand beside nobody.
        let all: Vec<_> = self.rows.kin(id).filter(|t| its(t)).map(|t| t.id).chain([id]).collect();
        things.sort_unstable();
        things.push(id);
        if settled {
            self.out_of_sight(&things, &own, &all);
        }
        own.into_iter().for_each(|it| self.belongs(it));
        things.into_iter().for_each(|id| self.press_settle(id, settled));
    }

    /// `own`: what stands in the side of one of them and stays. `all`: also what goes out of its tab with them.
    pub(crate) fn out_of_sight(&mut self, things: &[ThingId], own: &[ThingId], all: &[ThingId]) {
        let was = self.places.now;
        things.iter().for_each(|it| {
            self.places.behind.remove(it);
            self.places.lent.retain(|lent| lent != it);
            self.places.watches.remove(it);
        });
        self.stands_alone(own);
        self.places.take_out(all, false);
        // Another session that stood beside it there keeps the person.
        let stays = was.filter(|it| self.places.now != Some(*it) && self.places.tab(*it).is_some());
        stays.into_iter().for_each(|it| self.places.go(it));
        self.begin_anew(was);
        self.stale = true;
    }

    /// Out of the side of a session, each into a tab of its own. Whoever looks at something else goes on with that.
    fn stands_alone(&mut self, tools: &[ThingId]) {
        for id in tools {
            let view = View::Thing(*id);
            let tab = self.places.tab_of(view).filter(|it| it.pane_of(view).is_some_and(|pane| it.tooled(pane)));
            let Some(tab) = tab.map(|it| it.id) else { continue };
            let stood = Some(self.places.stands()).filter(|_| self.places.now != Some(tab));
            self.places.put(crate::Hold::Thing(*id), crate::Onto::Strip(None), self.strip(view));
            stood.into_iter().for_each(|it| self.places.stay(it));
        }
    }

    /// The last press is the last one, whatever the clocks of the computers and of other windows say: its time is behind that
    /// of all that are settled. One that is far ahead says nothing: its clock was wrong.
    pub(crate) fn settles_at(&self) -> Ms {
        let last = self.rows.settled().next().into_iter().chain(self.rows.awake().filter(|it| it.settled));
        let last = last.map(|it| it.put_away().saturating_add(1)).filter(|at| *at <= self.now + AHEAD).max();
        last.map_or(self.now, |last| last.max(self.now))
    }

    pub(crate) fn press_settle(&mut self, id: ThingId, settled: bool) {
        let at = settled.then(|| self.settles_at());
        self.act(id.0, Act::Settle { id, settled, at });
        // One that comes back has its place again.
        if !settled {
            self.groups.put.insert(id);
        }
    }

    /// Changes to the session itself, separate from messages and the draft.
    pub fn pending_changes(&self, id: ThingId) -> bool {
        self.slips.get(&id.0).is_some_and(|s| self.hosts[s.h].road.is_none() && s.acts.iter().any(Sending::change))
    }

    pub fn cancel_changes(&mut self, id: ThingId) {
        if !self.pending_changes(id) {
            return;
        }
        let Some(slip) = self.slips.get_mut(&id.0) else { return };
        for sending in slip.acts.extract_if(.., |s| s.change()) {
            self.acts.remove(&sending.id);
        }
        self.keep_slip(id.0, true);
        self.overlay(id.0);
        self.stale = true;
    }

    /// For good, with what it carries.
    pub fn delete(&mut self, id: ThingId) {
        let its: Vec<_> = self.rows.kin(id).filter(|t| self.parent(t) == Some(id)).map(|t| t.id).collect();
        its.into_iter().chain([id]).for_each(|id| self.act(id.0, Act::Delete { id }));
    }

    /// The thread in whose tab this stands, on the same computer.
    pub(crate) fn beside_whom(&self, id: ThingId) -> Option<ThingId> {
        let tab = self.places.tab_of(View::Thing(id))?;
        let same = |t: &ThingId| self.host_of(t.0) == self.host_of(id.0);
        if let Some(talk) = tab.pane_of(View::Thing(id)).and_then(|it| self.whose_side(tab, it)) {
            return Some(talk).filter(same);
        }
        // Else that beside which it stands, on the same computer.
        let near = tab.pane_of(View::Thing(id)).and_then(|pane| self.talk_at(tab, pane)).filter(same);
        near.or_else(|| tab.views().into_iter().filter_map(|v| self.talk_in(v)).find(same))
    }

    /// A page or a terminal goes with the thread that it stands beside now, and one that stands alone with none, also
    /// when an agent opened it.
    pub(crate) fn belongs(&mut self, id: ThingId) {
        let by_agent = self.thing(id).is_some_and(|t| t.from.is_some());
        let to = self.beside_whom(id).or(by_agent.then_some(id));
        let tool = |t: &Thing| matches!(t.kind, Kind::Page { .. } | Kind::Terminal { .. });
        if self.thing(id).is_some_and(|t| tool(t) && t.with != to) {
            self.act(id.0, Act::With { id, to });
        }
    }

    /// Words whose thread is gone go into the box of a new one.
    pub fn rescue(&mut self, thing: ThingId) {
        let Some(slip) = self.slips.remove(&thing.0) else { return };
        let new = self.new_tab(Strip::Agent);
        let said = |it: &Sending| match &it.act {
            Act::Say { text, files, .. } => {
                let text = nova_model::own_words(text);
                Some((text.to_owned(), files.clone(), self.names_in(text, files)))
            }
            _ => None,
        };
        let said: Vec<_> = slip.acts.iter().rev().filter_map(said).collect();
        let to = self.slip(new);
        to.give_back(&slip.text, &slip.files, &[], &[]);
        (to.notes, to.named, to.there) = (slip.notes, slip.named, slip.there);
        for (text, files, named) in &said {
            to.give_back(text, files, named, &[]);
        }
        said.iter().for_each(|it| self.lies_there(new, &it.1));
        // First the new place, then the old one goes.
        self.keep_slip(new.0, true);
        self.throw_away(thing);
    }

    /// A new thread in front with these words in its box. Nothing goes out: the person says what to do with it.
    pub fn hand(&mut self, words: &str) {
        let new = self.new_tab(Strip::Agent);
        self.slip(new).give_back(words, &[], &[], &[]);
        self.keep_slip(new.0, true);
    }

    /// Into this box, behind what one has begun to write there.
    pub fn adds_words(&mut self, thing: ThingId, words: &str) {
        let was = self.paper(thing).text.trim_end();
        let all = if was.is_empty() { words.to_owned() } else { format!("{was}\n{words}") };
        self.typed(thing, &all);
        self.show(Show::Box(thing));
    }

    /// The person does not want these words any more.
    pub fn throw_away(&mut self, thing: ThingId) {
        self.slips.remove(&thing.0);
        self.acts.retain(|_, about| *about != thing.0);
        self.keep_slip(thing.0, true);
        self.stale = true;
    }

    // How it goes out, and what comes back.

    /// The slip of a thing, about to change by typing.
    pub(crate) fn slip(&mut self, thing: ThingId) -> &mut Slip {
        let h = self.host_for(thing);
        // A late edit or attachment can turn a copy into something to recover.
        self.stale |= !self.rows.contains_key(&thing.0) && !self.places.holds(View::New(thing));
        self.typing.insert(thing.0);
        self.slips.entry(thing.0).or_insert_with(|| Slip { h, ..Slip::default() })
    }

    /// Where it is, or will be.
    pub fn host_for(&self, thing: ThingId) -> usize {
        let chosen = || self.host_of(self.project_chosen(thing)?.0);
        let usual = || self.host_of(self.places.tab_of(crate::View::New(thing))?.project?.0);
        let usual = || self.who_answers(usual().unwrap_or_else(|| self.home()));
        self.host_of(thing.0).or_else(chosen).unwrap_or_else(usual)
    }

    /// For a new one for which nobody chose a computer: the usual one `h`. When that is away, or when it is known that nobody
    /// can answer there, and somebody can on another one that is on, it is that. One that only connects is not away yet, and
    /// without its engine this computer is still where the person sits.
    fn who_answers(&self, h: usize) -> usize {
        let Some(it) = self.hosts.get(h).filter(|it| !it.room()) else { return h };
        let has = |it: &crate::Host| it.agents_known && it.agents.iter().any(crate::first::answers);
        let away = it.reach == Reach::Away && h != self.home();
        if !away && (!it.agents_known || has(it)) {
            return h;
        }
        let good = |at: &usize| {
            let it = &self.hosts[*at];
            !it.over && !it.room() && it.reach == Reach::Here && has(it)
        };
        std::iter::once(self.home()).chain(0..self.hosts.len()).find(good).unwrap_or(h)
    }

    /// Nothing is written in a new one any more, and nothing was chosen for it: it can be on another computer again.
    fn is_free_again(&mut self, thing: ThingId) {
        let free = |s: &Slip| {
            let chose = s.pick.is_some() || s.project.is_some() || s.group.is_some() || s.rights.is_some();
            s.text.is_empty() && s.is_empty() && !chose && s.acts.is_empty() && s.cards.is_empty()
        };
        if self.hosts.len() > 1 && self.slips.get(&thing.0).is_some_and(free) {
            self.slips.remove(&thing.0);
            self.keep_slip(thing.0, true);
        }
    }

    /// It is on this computer, so its files are too.
    pub fn is_here(&self, thing: ThingId) -> bool {
        self.host_of(thing.0) == Some(self.home()) && self.thing(thing).is_none_or(|it| it.on.is_none())
    }

    /// The place of this computer among them. Kept from the last time, they stand in any order.
    pub(crate) fn home(&self) -> usize {
        self.hosts
            .iter()
            .position(|it| it.road.as_deref() == Some(crate::HERE))
            .or_else(|| self.hosts.iter().position(|it| it.road.as_deref() == Some("web")))
            .unwrap_or(0)
    }

    /// The place of its computer among those of the desk.
    pub fn host_of(&self, about: Uuid) -> Option<usize> {
        self.rows.get(&about).map(|r| r.h).or_else(|| self.slips.get(&about).map(|s| s.h))
    }

    /// Something to do about a thing that is there.
    pub(crate) fn act(&mut self, about: Uuid, act: Act) {
        let fixed = matches!(
            act,
            Act::Rename { .. }
                | Act::Move { .. }
                | Act::Group { .. }
                | Act::Pin { .. }
                | Act::Settle { .. }
                | Act::Delete { .. }
        );
        if let Some(h) = self.host_of(about).filter(|_| !fixed || !self.is_nova(ThingId(about))) {
            let item = item_of(&act);
            self.act_on(h, about, act);
            self.touch(ThingId(about), item);
        }
    }

    pub(crate) fn act_on(&mut self, h: usize, about: Uuid, act: Act) {
        self.note(h, about, act);
        self.send_off(h, about);
    }

    pub(crate) fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    pub(crate) fn note(&mut self, h: usize, about: Uuid, act: Act) {
        let id = ActId(self.luck.id(self.now));
        let seq = self.next_seq();
        if let Act::Answer { ask, .. } = &act {
            self.refused.retain(|was, now| was != ask && *now != Some(*ask));
        }
        let follows = matches!(act, Act::Say { pick: None, .. }) && self.follows_thread(ThingId(about));
        let slip = self.slips.entry(about).or_insert_with(|| Slip { h, ..Slip::default() });
        // Typed before the computer was known.
        slip.h = h;
        let at = self.now;
        slip.acts.push(Sending {
            seq,
            id,
            act,
            at,
            follows,
            no: None,
            back: None,
            back_chosen: vec![],
            said: false,
            left: false,
            done: false,
        });
        self.acts.insert(id, about);
    }

    /// Writes down what was noted, shows it, and hands it out.
    pub(crate) fn send_off(&mut self, h: usize, about: Uuid) {
        self.overlay(about);
        self.hand_over(h);
        // What was handed over is written down already.
        if self.slips.get(&about).is_some_and(|s| s.acts.iter().any(|a| !a.said && !passes(&a.act))) {
            self.keep_slip(about, true);
        }
        self.show(Show::Box(ThingId(about)));
    }

    /// Its computer has it or hears of it with the next `take`. Before its engine is there nobody was told to make it, and
    /// what is said to it until then is lost.
    pub fn is_told(&self, thing: ThingId) -> bool {
        let waits = |it: &Sending| !it.said && matches!(it.act, Act::Make { .. } | Act::Fork { .. });
        !self.slips.get(&thing.0).is_some_and(|it| it.acts.iter().any(waits))
    }

    /// Everything for this computer that the link does not have, in order.
    pub(crate) fn hand_over(&mut self, h: usize) {
        let Some(road) = self.hosts[h].road.clone().filter(|_| self.hosts[h].reach == Reach::Here) else { return };
        let (mut due, mut leaves) = (vec![], vec![]);
        let (known, all) = (!self.waits_for_agents(h), self.all_known());
        for (about, slip) in self.slips.iter_mut().filter(|(_, s)| s.h == h) {
            // Perhaps it is on another computer: see what is on each of them first.
            // One that is to be deleted does not show any more.
            let under = self.under.get(about).is_some_and(Option::is_some);
            let host_only = !slip.acts.is_empty() && slip.acts.iter().all(|s| for_host(&s.act));
            if !all && !under && !host_only && !self.rows.contains_key(about) {
                continue;
            }
            // Sent before anyone said who can answer: it waits until then, and what comes after it too.
            let early = |s: &Sending| !known && s.needs_pick();
            let elsewhere = |id: &WorkspaceId| self.rows.get(&id.0).is_none_or(|r| r.h != h);
            let homeless = |s: &Sending| matches!(&s.act, Act::Make { workspace, .. } if elsewhere(workspace));
            // What its agent may do is settled before it hears anything more: an older engine says no to that. And its computer
            // lays down a fork beside everything else, so what is said in it waits until it is there.
            let mut asked = false;
            let mut settled = |s: &Sending| {
                let before = asked;
                asked |= !s.done && matches!(s.act, Act::RightsHere { .. } | Act::Fork { .. });
                !before
            };
            let due_now = slip.acts.iter_mut().take_while(|s| !early(s) && !homeless(s)).take_while(|s| settled(s));
            // Words that somebody changes here before they ever left wait for that, and so do those behind them.
            let edited = self.edits.get(&ThingId(*about)).map(|it| it.item);
            let mut behind = false;
            let mut stays = |s: &Sending| {
                behind |= !s.left && matches!(s.act, Act::Say { item, .. } if Some(item) == edited);
                behind && matches!(s.act, Act::Say { .. } | Act::Waiting { .. })
            };
            for sending in due_now.filter(|s| !stays(s) && s.no.is_none() && !s.said) {
                if !sending.left && !passes(&sending.act) && !leaves.contains(about) {
                    leaves.push(*about);
                }
                (sending.said, sending.left) = (true, true);
                if let Some((thing, false)) = sending.act.halts()
                    && let Some((_, since, _)) = self.stopped.get_mut(&thing)
                {
                    *since = self.now;
                }
                let about = (!for_host(&sending.act)).then_some(*about);
                due.push((sending.seq, about, Do { id: sending.id, act: sending.act.clone() }));
            }
        }
        // That it left is on the disk before it does.
        leaves.into_iter().for_each(|about| self.keep_slip(about, true));
        due.sort_by_key(|(seq, ..)| *seq);
        for (_, about, it) in due {
            self.outs.push(Out::Say { road: road.clone(), up: Up::Do(it) });
            if let Some(about) = about {
                self.retype(ThingId(about));
            }
        }
    }

    /// It is known who can answer here. Messages that waited for that get the usual one.
    pub(crate) fn agents_in(&mut self, h: usize) {
        if self.waits_for_agents(h) {
            return;
        }
        let early = |s: &Sending| !s.said && s.no.is_none() && s.needs_pick();
        let mine = self.slips.iter().filter(|(_, s)| s.h == h && s.acts.iter().any(early));
        for about in mine.map(|(about, _)| *about).collect::<Vec<_>>() {
            let usual = self.pick_of(ThingId(about));
            // It goes now, so from here on this one answers until the person chooses another.
            if let Some(pick) = &usual {
                self.first_pick(h, pick);
            }
            let acts = self.slips.get_mut(&about).into_iter().flat_map(|s| &mut s.acts);
            for sending in acts.filter(|s| early(s)) {
                if let Act::Say { pick, .. } = &mut sending.act {
                    *pick = usual.clone()
                }
            }
            self.keep_slip(about, true);
        }
        self.hand_over(h);
    }

    /// The thread in which the person did this, while it is on its way.
    pub fn acts_in(&self, id: ActId) -> Option<ThingId> {
        self.acts.get(&id).copied().map(ThingId)
    }

    pub(crate) fn done(&mut self, h: usize, id: ActId, outcome: Outcome) {
        let Some(about) = self.acts.get(&id).copied() else { return };
        // When it was refused the one that waits stands there as before, with what one can do for it.
        let starts = |it: &crate::Slip| it.acts.iter().any(|s| s.id == id && matches!(s.act, Act::StartNow { .. }));
        if self.slips.get(&about).is_some_and(starts) {
            self.shows_who_waits();
        }
        let Some(slip) = self.slips.get_mut(&about) else { return };
        let Some(at) = slip.acts.iter().position(|s| s.id == id) else { return };
        if h != slip.h {
            return;
        }
        if for_host(&slip.acts[at].act) {
            let act = slip.acts.remove(at).act;
            let empty = slip.acts.is_empty() && slip.is_empty() && slip.cards.is_empty();
            self.acts.remove(&id);
            if empty {
                self.slips.remove(&about);
            }
            self.keep_slip(about, true);
            let let_done = self.let_done(h, id, &outcome);
            let cleared = !let_done && self.cleared(h, id, &outcome);
            if !let_done && !cleared {
                if let Act::Account(nova_model::DoAccount::SignsOut { .. }) = act {
                    let said = if let Outcome::No(no) = &outcome { Err(no.words.clone()) } else { Ok(()) };
                    self.signed_out.push((id, said));
                    self.show(Show::Control);
                } else if let Outcome::No(no) = &outcome {
                    self.say_note(&no.words);
                } else if matches!(act, Act::Clear)
                    && let Some(road) = self.hosts[h].road.clone()
                {
                    self.ask_takes(&road, true);
                }
            }
            // It is as it was.
            if let (Act::Program { agent, .. }, Outcome::No(_)) = (&act, &outcome)
                && let Some(it) = self.hosts[h].health.get_mut(&nova_model::health::Part::Agent(agent.clone()))
            {
                it.out = None;
            }
            if matches!(act, Act::Account(_)) && matches!(outcome, Outcome::No(_)) {
                self.ask(h, crate::Asked::Agents, nova_model::Get::Agents);
            }
            return;
        }
        let thing = ThingId(about);
        let item = item_of(&slip.acts[at].act);
        let held = self.chats.iter().find(|c| c.thing == thing).zip(item).and_then(|(c, i)| c.item(i));
        let makes = matches!(slip.acts[at].act, Act::Make { .. } | Act::MakeWorkspace { .. } | Act::Fork { .. });
        let lets = matches!(slip.acts[at].act, Act::RightsHere { .. });
        let forks = matches!(slip.acts[at].act, Act::Fork { .. });
        // One that came too late says nothing: what was chosen after it counts.
        let strict = lets && matches!(&outcome, Outcome::No(no) if no.code != NoCode::Late);
        let late = matches!(&outcome, Outcome::No(no) if no.code == NoCode::Late);
        let no: Option<String> = match outcome {
            Outcome::Ok => None,
            // The host has it already, by an act that was forgotten there or here. Nobody else makes these ids.
            Outcome::No(no) if no.code == NoCode::Clash && (held.is_some() || makes) => None,
            Outcome::No(no) => Some(words::of_note(&no.words).into()),
        };
        let left = no.is_none() && matches!(slip.acts[at].act, Act::Room(nova_model::rooms::DoRoom::Leave { .. }));
        let adding = matches!(slip.acts[at].act, Act::AddSkill { .. });
        let added = adding && no.is_none();
        let moved = match slip.acts[at].act {
            Act::RemoveSkill { id, .. } => Some((id, false, no.is_none())),
            Act::BringSkill { id, .. } => Some((id, true, no.is_none())),
            _ => None,
        };
        let mut back = None;
        if let Some(why) = no.as_ref().filter(|_| strict) {
            // They were meant for an agent that may less or more than it would now.
            let waits = slip.acts[at..].iter_mut().filter(|s| !s.said && matches!(s.act, Act::Say { .. }));
            waits.for_each(|s| s.no = Some(why.clone()));
        }
        match (no, &slip.acts[at].act) {
            (Some(why), Act::Say { pick, .. }) => {
                if slip.can_restore_pick(at) {
                    slip.pick.clone_from(pick);
                    slip.picked = false;
                }
                slip.acts[at].no = Some(why);
            }
            // Nothing that the person did: it has a later word, or is too old to know this.
            (Some(_), Act::Know(_) | Act::Board { .. } | Act::Heads { .. }) => {
                slip.acts.remove(at);
                self.acts.remove(&id);
            }
            // It is asked again each time that it is reached. The setting says which one it is.
            (Some(_), Act::Tidy { .. }) => {
                slip.acts.remove(at);
                self.acts.remove(&id);
                self.hosts[h].no_tidy = true;
                self.show(Show::Control);
            }
            // It is too old to know this, so it counts here alone, as it did before.
            (Some(_), &Act::Plan(DoPlan::PutOff { thing, version, away })) => {
                // Not when that was taken back meanwhile.
                let last = slip.acts.iter().rev().find(|it| matches!(it.act, Act::Plan(DoPlan::PutOff { .. })));
                let counts = away && last.is_some_and(|it| it.id == id);
                self.off_only_here.extend(counts.then_some((thing, version)));
                slip.acts.remove(at);
                self.acts.remove(&id);
            }
            (Some(why), act) => {
                if let Some((thing, false)) = act.halts() {
                    self.stopped.remove(&thing);
                }
                if let Act::Batch { does: DoBatch::Stop, things, .. } = act {
                    things.iter().for_each(|it| _ = self.stopped.remove(it));
                }
                let answered = if let Act::Answer { ask, .. } = act { Some(*ask) } else { None };
                if let Act::SendAgainWith { pick, .. } = act
                    && slip.can_restore_pick(at)
                {
                    slip.pick = Some(pick.clone());
                    slip.picked = true;
                }
                let act = slip.acts.remove(at).act;
                let lost = plans::words_in(&act);
                if let Act::Remember { id, text, .. } = &act
                    && ![nova_model::tools::ROLE, nova_model::tools::WANTS].contains(id)
                {
                    self.not_known.push((*id, text.clone()));
                    self.show(Show::Control);
                }
                self.acts.remove(&id);
                if let Act::Waiting { does, .. } = act {
                    // What this window says beside that somebody writes is no news to them.
                    match does {
                        DoWaiting::Keep { item, words, .. } => {
                            let waits = self.chat(thing).is_some_and(|it| it.listed().contains(&item));
                            // A stop, or whoever removed it, has them already.
                            if !self.removed.iter().any(|it| it.1 == item) {
                                self.back_in_box(thing, item, &words);
                                self.say_note(match waits {
                                    true if !late => why.as_str(),
                                    true => words::NOT_KEPT,
                                    false => words::WAS_READ,
                                });
                            }
                            self.act(about, Act::Waiting { thing, does: DoWaiting::LetGo { item, by: self.me } });
                        }
                        DoWaiting::Hold { item, .. } => {
                            self.overlay(about);
                            self.hold_refused(thing, item, (!late).then_some(why.as_str()));
                        }
                        DoWaiting::LetGo { .. } => {}
                        // Another window was quicker, and has them.
                        DoWaiting::TooLate { .. } if late => {}
                        // It cannot wait again there, so it is not gone.
                        DoWaiting::Back { item } if !late => {
                            let said = self.chat(thing).and_then(|it| it.item(item)).map(|it| &it.body);
                            if let Some(Body::Said(said)) = said.cloned() {
                                self.back_to((thing, item), &said.text, &said.files, &said.chosen);
                                self.keep_slip(about, true);
                            }
                            self.say_note(&why);
                        }
                        _ => self.say_note(&why),
                    }
                    self.typing.insert(about);
                    self.overlay(about);
                    self.show(Show::Box(thing));
                    return;
                }
                if let Act::Fork { id, from } = act {
                    self.overlay(about);
                    self.no_fork(id, from);
                }
                match answered {
                    Some(ask) => self.answer_refused(thing, ask, &why),
                    None => self.say_note(&why),
                }
                if let Some((home, words)) = lost {
                    self.slip(home).give_back(&words, &[], &[], &[]);
                    self.keep_slip(home.0, true);
                    self.show(Show::Box(home));
                    self.say_note(words::BACK_IN_THE_BOX);
                }
            }
            (None, act) => {
                if let Some((thing, false)) = act.halts()
                    && let Some(stopped) = self.stopped.get_mut(&thing)
                {
                    stopped.2 = true;
                }
                // The words of an agent are not the person's, so they go into no box.
                if let Act::TakeBack { .. } = act {
                    back = match held {
                        Some(it) if is_there(it) => {
                            self.wants_back.insert(it.id);
                            None
                        }
                        // It was quicker.
                        Some(Item { body: Body::Said(said), .. }) if said.sent == Sent::Taken && !said.left_out => {
                            self.outs.push(Out::Show(Show::Note(words::HAS_READ.into())));
                            None
                        }
                        Some(Item { body: Body::Said(said), .. }) if !matches!(said.by, Who::Agent(_)) => {
                            Some((said.text.clone(), said.files.clone(), said.chosen.clone()))
                        }
                        None => {
                            let last = &mut slip.acts[at];
                            let chosen = std::mem::take(&mut last.back_chosen);
                            last.back.take().map(|(text, files)| (text, files, chosen))
                        }
                        _ => None,
                    };
                }
                slip.acts[at].done = true;
                self.acts.remove(&id);
                self.answered.insert(about);
            }
        }
        if let Some(((said, files, chosen), item)) = back.zip(item).filter(|it| !self.is_removed(thing, it.1)) {
            self.back_to((thing, item), &said, &files, &chosen);
            self.keep_slip(about, true);
        }
        if let Some((id, back, done)) = moved {
            self.skill_moved(id, back, done);
        }
        // Whoever refused it can know something newer.
        if added || moved.is_some() {
            self.refresh_skills(WorkspaceId(about));
        } else if adding {
            self.show(Show::Control);
        }
        if left && let Some(road) = self.road_of(thing).map(String::from) {
            self.show(Show::Left(road));
        }
        self.typing.insert(about);
        self.overlay(about);
        self.touch(thing, item);
        self.show(Show::Box(thing));
        if lets || forks {
            self.keep_slip(about, true);
            self.hand_over(h);
        }
    }

    /// Lets go of what was done. The answer to something asked twice comes before the list and the thread that have it
    /// in them, so until those are there it goes on showing.
    pub(crate) fn settle_acts(&mut self) {
        for about in std::mem::take(&mut self.answered) {
            let Some(slip) = self.slips.get_mut(&about) else { continue };
            if !self.hosts[slip.h].listed() || self.chats.iter().any(|c| c.thing.0 == about && c.lacks()) {
                self.answered.insert(about);
                continue;
            }
            let items: Vec<_> = slip.acts.extract_if(.., |s| s.done).map(|s| item_of(&s.act)).collect();
            self.typing.insert(about);
            self.overlay(about);
            items.into_iter().for_each(|item| self.touch(ThingId(about), item));
        }
    }

    fn touch(&mut self, thing: ThingId, item: Option<ItemId>) {
        if let (Some(chat), Some(item)) = (self.chats.iter_mut().find(|c| c.thing == thing), item) {
            chat.touch(item);
        }
    }

    /// Lays what has no answer yet over what the host said.
    pub(crate) fn overlay(&mut self, about: Uuid) {
        let h = self.slips.get(&about).map(|s| s.h).or_else(|| self.host_of(about));
        let Some(h) = h else { return };
        let waits = self.slips.get(&about).is_some_and(|s| s.waits().next().is_some());
        if waits {
            let shown = &self.rows;
            let mut row = self.under.entry(about).or_insert_with(|| shown.get(&about).map(|r| r.row.clone())).clone();
            for sending in self.slips.get(&about).into_iter().flat_map(Slip::waits) {
                // All times in the row are by the clock of its computer.
                let at = sending.at + self.hosts[h].fast;
                row = match sending.act {
                    Act::Fork { id, from } if row.is_none() => {
                        self.thing(from).map(|it| Row::Thing(it.fork(id, u64::MAX, at)))
                    }
                    _ => apply(&sending.act, row, at),
                };
            }
            // It asked more than this one thing, and goes on asking when this is answered.
            let answers = |slip: &Slip| slip.waits().any(|it| matches!(it.act, Act::Answer { .. }));
            if self.slips.get(&about).is_some_and(answers)
                && let Some(Some(Row::Thing(was))) = self.under.get(&about)
                && was.mark == Mark::Asks
                && self.open_asks(ThingId(about)).next().is_some()
                && let Some(Row::Thing(thing)) = &mut row
                && matches!(thing.mark, Mark::Working { .. })
            {
                thing.mark = Mark::Asks;
            }
            self.put(about, h, row);
        } else if let Some(row) = self.under.remove(&about) {
            self.put(about, h, row);
        }
        self.retype(ThingId(about));
    }

    /// Gives the open thread the messages that still wait here.
    pub(crate) fn retype(&mut self, thing: ThingId) {
        let Some(chat) = self.chats.iter_mut().find(|c| c.thing == thing) else { return };
        let Some(slip) = self.slips.get_mut(&thing.0) else { return chat.typed(vec![]) };
        // It is in the thread, so the host has it, whatever it said about the act.
        let there = |s: &Sending| s.no.is_some() && item_of(&s.act).is_some_and(|i| chat.item(i).is_some());
        if slip.acts.iter().any(there) {
            slip.acts.retain(|s| !there(s));
            self.typing.insert(thing.0);
        }
        let host = &self.hosts[slip.h];
        let typed = slip.acts.iter().filter_map(|s| {
            let Act::Say { item, text, files, pick, how, chosen, .. } = &s.act else { return None };
            let state = match &s.no {
                Some(why) => State::Refused(why.clone()),
                None if s.said && host.reach == Reach::Away && host.road.as_deref() != Some(HERE) => {
                    State::Lost(host.called().into(), crate::words::is_gone(host.trouble == crate::words::SILENT))
                }
                None if s.said || host.reach == Reach::Here => State::Going,
                None if host.reach == Reach::Coming => State::Comes,
                None => State::Away(host.called().into()),
            };
            let said = Said {
                by: Who::Me,
                text: text.clone(),
                files: files.clone(),
                pick: pick.clone(),
                sent: Sent::Waiting,
                answers: vec![],
                left_out: false,
                chosen: chosen.clone(),
            };
            let stands = how.is_next().then_some(0);
            let item = Item { id: *item, thing, n: 0, rev: 0, at: s.at, run: None, stands, body: Body::Said(said) };
            Some(Typed { item, state })
        });
        chat.typed(typed.collect());
        // The answer to the act can come after the list, which has said then what its session does.
        chat.list_heard(host.since);
        // An answer that is on its way says so where it was asked.
        let answers =
            slip.waits().filter_map(|s| if let Act::Answer { ask, .. } = &s.act { Some(ItemId(ask.0)) } else { None });
        answers.for_each(|it| chat.touch(it));
    }

    /// Words that the person sent have not left this device.
    pub fn waits_to_go(&self, thing: ThingId) -> bool {
        self.slips.get(&thing.0).is_some_and(Slip::waits_to_go)
    }

    /// A message handed to the link can still be waiting for the host to mark its thread as working.
    pub fn is_saying(&self, thing: ThingId) -> bool {
        self.slips.get(&thing.0).is_some_and(|s| s.waits().any(|it| it.said && matches!(it.act, Act::Say { .. })))
    }

    /// The person has answered this, and its computer has not said yet that it knows.
    pub fn is_answering(&self, thing: ThingId, ask: AskId) -> bool {
        self.is_sending(thing, ItemId(ask.0))
    }

    /// Puts to this question the answer that is still on its way.
    pub(crate) fn my_answer(&self, thing: ThingId, q: &mut crate::Question) {
        let Some(slip) = self.slips.get(&thing.0) else { return };
        let mine = |s: &Sending| {
            if let Act::Answer { ask, answer } = &s.act {
                (*ask == q.id).then(|| crate::row::chose(answer, q.choices, q.always, q.wants.is_some()))
            } else {
                None
            }
        };
        q.yours = slip.waits().find_map(mine);
        let host = &self.hosts[slip.h];
        q.note = q.yours.as_ref().filter(|_| host.reach == Reach::Away).map(|_| crate::words::waits_for(host.called()));
    }

    /// Whether the person asked for something about this item that has no answer yet.
    pub(crate) fn is_sending(&self, thing: ThingId, id: ItemId) -> bool {
        self.slips.get(&thing.0).into_iter().flat_map(Slip::waits).any(|s| item_of(&s.act) == Some(id))
    }
}

/// Its agent has this message, and nobody knows yet whether it was read.
pub(crate) fn is_there(item: &Item) -> bool {
    item.stands.is_some() && matches!(&item.body, Body::Said(said) if said.sent == Sent::Starting)
}
