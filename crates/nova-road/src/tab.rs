//! The tab shows one agent thread at a time. All decisions and drafts still live in the desk.
use nova_desk::{
    Arrived, AtBox, Desk, Doing, Far, Hand, Helper, InList, Is, Left, Offer, Offered, Out, Question, Reach, Shape,
    Show, Sign, Strip, View, With, far, goes, plan_says, words,
};
use nova_model::{
    Answer, AskId, DecisionId, DraftId, Fares, How, ItemId, Kind, Mark, NOT_ENDED, Routine, RoutineId, StepId, ThingId,
    Tool, Who, WorkspaceId, called, does, first_line, plain,
    plans::{By, DoPlan, State},
    rooms::May,
    routines::{self, Came, DoRoutine},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::rc::Rc;

#[path = "inbox.rs"]
mod inbox;
#[path = "picture.rs"]
mod picture;
#[path = "prints.rs"]
mod prints;
#[path = "reading.rs"]
mod reading;
#[path = "small.rs"]
mod small;
#[path = "talk.rs"]
mod talk;
pub use {
    inbox::Inbox,
    picture::{Picture, Pictures, news},
    prints::Prints,
    reading::Reading,
    small::Small,
};

#[cfg(test)]
thread_local! {
    /// How many sessions and how many rows of a talk were made for the page so far.
    pub static MADE: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    New,
    Open { thread: ThingId },
    Fold { group: Option<String> },
    More { folders: bool },
    Pin { thread: ThingId, pinned: bool },
    Rename { thread: ThingId, was: String, name: String },
    Group { thread: ThingId, was: Option<String>, group: Option<String>, create: Option<bool> },
    Settle { thread: ThingId, settled: bool },
    // With what the person changed, as the page had it.
    Edit { thread: ThingId, text: String, was: Option<String> },
    Recover { thread: ThingId, text: String },
    // What to do with words from another device, and which of their versions stood on the screen.
    Draft { thread: ThingId, draft: DraftId, rev: String, with: With },
    // With the words that stood in the box. Another device can have changed them since, and nobody may send, least of all
    // to a guest, what they never saw.
    // `ask`: the question that they answer.
    Send { thread: ThingId, text: String, ask: Option<AskId> },
    Steer { thread: ThingId, text: String },
    Choose { thread: ThingId, ask: AskId, index: u32 },
    // Several of the answers at once.
    Picks { thread: ThingId, ask: AskId, picks: Vec<u32> },
    // These wait as one line, or stand there whole again. `ticks`: what is ticked in the first of them so far. That is no answer,
    // and their agent hears nothing of it.
    Aside { thread: ThingId, asks: Vec<AskId>, aside: bool, ticks: Option<Vec<u32>> },
    Stop { thread: ThingId },
    // One of the rows behind `@`, by its place and its name, for the words with which it was seen.
    Put { thread: ThingId, text: String, n: usize, name: String },
    // One of the presses that `Plan` offers. It names what was read, so it never does something else.
    Plan { act: DoPlan },
    Older { thread: ThingId },
    // What a step did, or what a turn did before its last words.
    Unfold { thread: ThingId, row: String },
    // A message that did not go, or not yet: once more, or back.
    Again { thread: ThingId, item: ItemId },
    TakeBack { thread: ThingId, item: ItemId },
    // One that waits goes before all that runs.
    Now { thread: ThingId, item: ItemId },
    // It was to go on by itself once its plan is open, and waits for the person instead.
    Stays { thread: ThingId, decision: DecisionId },
    // Who answers: the list opens, and what is pressed in it.
    Models { thread: ThingId },
    OlderModels { group: usize },
    Model { n: usize, name: String, last: Option<bool> },
    Effort { step: usize },
    // New chats begin with the one that is chosen in the open list.
    ForNew,
    // Where a new thread works, and on which computer.
    Project { thread: ThingId, project: WorkspaceId },
    Computer { thread: ThingId, n: usize, name: String },
    // A command that runs on behind, or a helper within the program.
    StopCall { thread: ThingId, call: ItemId },
    // The commands of which one sees what they print.
    Prints { thread: ThingId, calls: Vec<ItemId> },
    // A helper that failed or was stopped is to go on, or its session goes on without it.
    GoesOn { thread: ThingId, helper: ThingId, without: bool },
    // What agents said to each other: to where one of it stands, and what was said before.
    Letter { thread: ThingId, id: ItemId, answer: bool },
    OlderLetters { thread: ThingId },
    Read { thread: ThingId, item: ItemId, request: u32 },
    // `shot`: a picture that an answer names, and not a file to read.
    Look { thread: ThingId, file: String, request: u32, shot: Option<bool> },
    Name { thread: ThingId, was: String, name: String },
    Leave { thread: ThingId, discard: bool },
    Routine { text: String },
    Pause { routine: RoutineId, revision: String, paused: bool },
}

fn thread_view(desk: &Desk, id: ThingId) -> Option<View> {
    if let Some(thing) = desk.thing(id) {
        return matches!(thing.kind, Kind::Thread { .. }).then_some(View::Thing(id));
    }
    desk.tabs().iter().find(|tab| tab.main == View::New(id)).map(|tab| tab.main)
}

/// A helper within the program of its session. It hears nobody but that.
fn inside(desk: &Desk, id: ThingId) -> bool {
    desk.thing(id).is_some_and(|it| it.inside)
}

/// What the page of a helper that did not get to its end offers: it goes on, or one goes on without it.
fn ways(desk: &Desk, id: ThingId) -> &'static [&'static str] {
    owned(desk, id).map_or(&[], |_| desk.next_of(id))
}

/// Over the box: it is settled, with the way back, or did not get to its end, with what one can do. One within the program of
/// its session is not settled by itself.
fn away(desk: &Desk, id: ThingId) -> Option<Value> {
    let ways = ways(desk, id);
    let again = ways.first();
    if inside(desk, id) {
        let mut line = json!({"back":null, "is":desk.word_of(&desk.helper(id)?), "says":"", "again":again?});
        if let Some(without) = ways.get(1) {
            line["without"] = (*without).into();
        }
        return Some(line);
    }
    let (back, name) = desk.settled_by(id)?;
    let mut line = json!({"back":back, "is":words::SETTLED, "says":words::put_away(name)});
    if let Some(again) = again {
        // On a narrow phone two ways leave no place for the hint.
        (line["again"], line["says"]) = ((*again).into(), "".into());
    }
    Some(line)
}

/// The call that ends this one alone.
fn ends(desk: &Desk, it: &Helper) -> Option<ItemId> {
    it.runs.filter(|it| !it.1).map(|it| it.0).or_else(|| desk.stops_helper(it.thing?))
}

fn owned(desk: &Desk, id: ThingId) -> Option<&nova_model::Thing> {
    if desk.nova()? == id {
        return None;
    }
    desk.thing(id).filter(|t| matches!(t.kind, Kind::Thread { .. }))
}

pub fn declined(message: &str) -> &'static str {
    if let Ok(Action::Routine { text }) = serde_json::from_str(message) {
        match routines::read(&text) {
            None => return "Enter a time and what to do, for example every day at 8:00, summarize my email.",
            Some((_, words)) if words.len() > 1000 => return "Use a shorter sentence.",
            _ => {}
        }
    }
    "This changed in the meantime. Review it again."
}

// The host decides every act. Leave controls off until the desk knows the owner or a live grant.
fn may(desk: &Desk, thread: ThingId) -> May {
    if desk.nova().is_some() {
        return May::Ask;
    }
    let Some(room) = desk.room(thread).filter(|r| r.me.is_some()) else { return May::Read };
    match desk.computers().first() {
        Some(c) if c.reach == Reach::Here => room.may(),
        // Only a local break can queue a message. A refusal or an unknown reason cannot.
        Some(c) if c.reach == Reach::Coming || [nova_link::AWAY, words::SILENT].contains(&&*c.words) => {
            room.may().min(May::Write)
        }
        _ => May::Read,
    }
}

// While the box was open, one edit could be on the way and more letters still in the box.
// Remember only the local draft. It gives no right to send it.
#[derive(Default)]
pub struct Draft {
    here: Option<ThingId>,
    gone: Option<ThingId>,
}

impl Draft {
    pub fn shown(&mut self, desk: &Desk) {
        let current = desk.front().thing();
        if self.here.is_some() && self.here != current {
            self.gone = self.here.filter(|&id| thread_view(desk, id).is_none());
        }
        self.here = current.filter(|&id| self.here == Some(id) || may(desk, id) >= May::Write);
    }

    pub fn finish(&mut self, desk: &mut Desk, message: &str) -> bool {
        match serde_json::from_str(message) {
            Ok(Action::Edit { thread, text, was })
                if self.here == Some(thread) && desk.front().thing() == self.here =>
            {
                match was {
                    Some(was) => desk.typed_over(thread, &was, &text),
                    None => desk.typed(thread, &text),
                }
            }
            // One last local write for the Inbox. Never replace a live session's draft.
            Ok(Action::Recover { thread, text })
                if self.gone == Some(thread)
                    && desk.nova().is_some()
                    && thread_view(desk, thread).is_none()
                    && !text.trim().is_empty() =>
            {
                self.gone = None;
                desk.typed(thread, &text);
            }
            _ => return false,
        }
        true
    }
}

fn unsent(desk: &Desk, thread: ThingId) -> bool {
    let paper = desk.paper(thread);
    !paper.text.is_empty()
        || !paper.files.is_empty()
        || desk.waits_to_go(thread)
        // It was handed to a line that is gone by now, so nobody knows whether it arrived.
        || desk.is_saying(thread) && desk.computer_at("web").is_none_or(|it| it.reach != Reach::Here)
        || desk.talk(thread).any(|row| matches!(row.is, Is::Said(m) if *m.by == Who::Me && m.note.is_some()))
}

// Only a guest can leave. An owner can be looking at the same room on another phone.
pub fn leave(desk: &mut Desk, message: &str) -> Option<Reach> {
    let Ok(Action::Leave { thread, discard }) = serde_json::from_str(message) else { return None };
    let at = desk.computer_at("web")?;
    if !at.room
        || desk.front().thing() != Some(thread)
        || desk.room(thread)?.me.is_none()
        || desk.road_of(thread) != Some("web")
        || !discard && unsent(desk, thread)
    {
        return None;
    }
    let reach = at.reach;
    // The page offers it too while the computer is away or the phone itself is offline. Then the room goes from here alone.
    if reach == Reach::Here {
        desk.leave_room(thread);
    }
    Some(reach)
}

/// A late click belongs to the thread and question that were on screen when it was made.
pub fn act(desk: &mut Desk, message: &str) -> bool {
    let Ok(action) = serde_json::from_str::<Action>(message) else { return false };
    let current = desk.front().thing();
    let allowed = current.map_or(May::Read, |id| may(desk, id));
    match action {
        Action::New if desk.nova().is_some() => {
            desk.new_tab(Strip::Agent);
        }
        Action::Open { thread } => {
            let Some(view) = thread_view(desk, thread) else { return false };
            desk.go(view);
        }
        Action::Fold { group: None } => desk.fold_default(),
        Action::Fold { group: Some(name) }
            if desk
                .left()
                .iter()
                .any(|line| matches!(line, Left::Group(i) if desk.group(*i).is_some_and(|g| g.name == name))) =>
        {
            desk.fold_group(&name);
        }
        Action::More { folders: false } => desk.more_default(),
        Action::More { folders: true } => desk.more_folders(),
        Action::Pin { thread, pinned } if owned(desk, thread).is_some_and(|t| t.pinned != pinned) => {
            desk.pin(thread, pinned);
        }
        Action::Rename { thread, was, name }
            if owned(desk, thread).is_some_and(|t| t.name == was) && !name.trim().is_empty() =>
        {
            desk.rename(thread, name.trim());
        }
        Action::Group { thread, was, mut group, create }
            if owned(desk, thread).is_some_and(|t| t.group == was)
                && group.as_ref().map_or(create != Some(true), |name| !name.trim().is_empty()) =>
        {
            if create == Some(true)
                && let Some(name) = &mut group
            {
                *name = desk.make_group(name.trim());
            }
            desk.put_in_group(thread, group.as_deref().map(str::trim));
            desk.unfold_to(thread);
        }
        Action::Settle { thread, settled } if owned(desk, thread).is_some_and(|t| t.settled != settled) => {
            desk.settle(thread, settled);
            if !settled {
                desk.unfold_to(thread);
            }
        }
        Action::Edit { thread, text, was } if Some(thread) == current && allowed >= May::Write => match was {
            Some(was) => desk.typed_over(thread, &was, &text),
            None => desk.typed(thread, &text),
        },
        Action::Put { thread, text, n, name }
            if Some(thread) == current && allowed == May::Ask && desk.paper(thread).text == text =>
        {
            let Some((at, all)) = names(desk, thread) else { return false };
            let Some(it) = all.get(n).filter(|it| it.name == name) else { return false };
            desk.puts(thread, at, it);
        }
        Action::Draft { thread, draft, rev, with } if Some(thread) == current && allowed >= May::Write => {
            let Some(it) = desk.also(thread) else { return false };
            if it.id != draft || draft_revision(it.rev, desk.paper(thread).text) != rev {
                return false;
            }
            desk.take_draft(thread, (draft, it.rev), with);
        }
        // One that hears only its session: the words go through that.
        Action::Send { thread, text, ask: None } | Action::Steer { thread, text }
            if Some(thread) == current && inside(desk, thread) =>
        {
            if allowed != May::Ask || text.trim().is_empty() || desk.paper(thread).text != text {
                return false;
            }
            desk.tell_helper(thread);
        }
        Action::Send { thread, text, ask }
            if Some(thread) == current && allowed >= May::Write && desk.paper(thread).text == text =>
        {
            let Some(ask) = ask else {
                desk.send(thread, Some(How::Next));
                return true;
            };
            if text.trim().is_empty() || !answers(desk, thread, ask) {
                return false;
            }
            desk.typed(thread, "");
            desk.answer_in_words(thread, ask, text.trim());
        }
        Action::Steer { thread, text }
            if Some(thread) == current && allowed == May::Ask && desk.paper(thread).text == text =>
        {
            desk.send(thread, Some(How::Now));
        }
        Action::Stop { thread } if Some(thread) == current && allowed == May::Ask => {
            if !inside(desk, thread) {
                desk.stop(thread);
            } else if let Some((from, call)) = desk.thing(thread).and_then(|it| it.from).zip(desk.stops_helper(thread))
            {
                desk.stop_call(from, call);
            } else {
                return false;
            }
        }
        Action::Plan { act }
            if Some(act.thing()) == current && plan(desk, act.thing()).is_some_and(|it| it.has(&act)) =>
        {
            desk.do_plan(act);
        }
        Action::Older { thread } if Some(thread) == current => desk.scrolled_up(thread),
        Action::Unfold { thread, row } if Some(thread) == current => {
            let Some(id) = talk::find(desk, thread, &row) else { return false };
            desk.unfold(thread, id);
        }
        Action::Again { thread, item } if said(desk, thread, item).is_some_and(|it| it.0) => {
            desk.send_again(thread, item)
        }
        Action::TakeBack { thread, item }
            if told(desk, thread, item)
                || said(desk, thread, item).is_some_and(|it| it.1)
                || cancels(desk, thread, item) =>
        {
            desk.take_back(thread, item)
        }
        Action::Now { thread, item } if said(desk, thread, item).is_some_and(|it| it.2) => desk.send_now(thread, item),
        Action::Stays { thread, decision }
            if Some(thread) == current && desk.goes_on_later(thread).is_some_and(|it| it.0 == decision) =>
        {
            desk.undo(decision)
        }
        Action::Models { thread } if Some(thread) == current && desk.nova().is_some() => desk.choose_model(thread),
        Action::OlderModels { group } if desk.choosing().is_some() => desk.unfold_models(group),
        Action::Model { n, name, last }
            if desk.choosing().is_some_and(|it| it.all.get(n).is_some_and(|it| it.name == name)) =>
        {
            if last == Some(true) { desk.take_last(n) } else { desk.take_model(n) }
        }
        Action::Effort { step } if desk.choosing().is_some_and(|it| step < it.efforts().len()) => {
            desk.take_effort(step)
        }
        Action::ForNew if desk.for_new().is_some() => desk.use_for_new(),
        Action::Project { thread, project }
            if desk.front() == View::New(thread) && desk.projects().iter().any(|it| it.id == project) =>
        {
            desk.choose_project(thread, project);
        }
        Action::Computer { thread, n, name }
            if desk.front() == View::New(thread)
                && desk.own_computers().iter().any(|it| it.0 == n && it.1.name == name) =>
        {
            desk.choose_computer(thread, n);
        }
        Action::GoesOn { thread, helper, without }
            if Some(thread) == current
                && allowed == May::Ask
                && owned(desk, helper).is_some_and(|it| it.undecided() && it.from == Some(thread)) =>
        {
            if without {
                desk.settle(helper, true)
            } else {
                desk.again(helper)
            }
        }
        // From its own page. Where its session does it, one goes there.
        Action::GoesOn { thread, helper, without }
            if Some(thread) == current
                && allowed == May::Ask
                && thread == helper
                && ways(desk, helper).len() > usize::from(without) =>
        {
            if without {
                desk.go_without(helper);
                return true;
            }
            desk.again(helper);
            if let Some(from) = desk.thing(helper).filter(|it| it.inside).and_then(|it| it.from) {
                desk.go(View::Thing(from));
            }
        }
        Action::StopCall { thread, call }
            if Some(thread) == current
                && allowed == May::Ask
                && (desk.helping(thread).iter().any(|it| ends(desk, it) == Some(call))
                    || desk.commands(thread).iter().any(|it| it.id == call && !it.stops)) =>
        {
            desk.stop_call(thread, call);
        }
        Action::Name { thread, was, name } if Some(thread) == current => {
            let Some(room) = desk.company(thread) else { return false };
            let me = match room.me {
                None if desk.nova().is_some() => Some(&room.owner),
                id => room.guests.iter().find(|g| Some(g.who.id) == id).map(|g| &g.who),
            };
            let name = name.trim();
            if !desk.computers().first().is_some_and(|c| c.reach == Reach::Here)
                || !me.is_some_and(|p| p.name == was)
                || name.is_empty()
                || name.chars().count() > 40
            {
                return false;
            }
            desk.call_me(thread, name);
        }
        Action::Letter { thread, id, answer } if Some(thread) == current => {
            let work = desk.work_of(thread);
            let place = desk
                .trace(work)
                .and_then(|it| it.letters().find(|it| it.id == id && it.answer == answer))
                .map(|it| it.place);
            let Some(place) = place.filter(|it| desk.thing(it.0).is_some()) else { return false };
            desk.go_to_letter(work, place);
        }
        Action::OlderLetters { thread } if Some(thread) == current => desk.older_letters(desk.work_of(thread)),
        Action::Choose { thread, ask, index } if Some(thread) == current => return answer(desk, thread, ask, &[index]),
        Action::Picks { thread, ask, picks } if Some(thread) == current => return answer(desk, thread, ask, &picks),
        Action::Aside { thread, asks, aside, ticks } if Some(thread) == current => {
            // One that was answered elsewhere meanwhile has gone by itself.
            let all = desk.questions(thread);
            let open: Vec<_> = all.iter().map(|q| q.id).filter(|it| asks.contains(it)).map(AtBox::Asks).collect();
            if open.is_empty() {
                return false;
            }
            let takes = |q: &&Question| q.many && asks.first() == Some(&q.id);
            let many = all.iter().find(takes).map(|q| (q.id, q.choices.len()));
            if let Some((ticks, (ask, of))) = ticks.zip(many) {
                desk.ticks(thread, ask, ticks.into_iter().filter(|it| (*it as usize) < of).collect());
            }
            desk.puts_aside(thread, &open, aside);
        }
        Action::Routine { text } => {
            return routines::read(&text).is_some_and(|(_, what)| what.len() <= 1000) && desk.add_routine(&text);
        }
        Action::Pause { routine, revision, paused }
            if desk.nova().is_some()
                && desk.routine(routine).is_some_and(|it| {
                    it.rev != 0 && it.rev.to_string() == revision && it.paused.is_some() != paused
                }) =>
        {
            desk.do_routine(DoRoutine::Pause { id: routine, paused });
        }
        _ => return false,
    }
    true
}

/// What the desk wants. A phone has no place to tell several something, so words to them that were taken back stand in the box
/// of their session with whom they are for.
pub fn takes(desk: &mut Desk) -> Vec<Out> {
    let mut all = desk.take();
    let back = all.extract_if(.., |it| matches!(it, Out::Show(Show::Back { .. }))).collect::<Vec<_>>();
    for out in back {
        if let Out::Show(Show::Back { of, to, words }) = out {
            if let [one] = to[..] {
                desk.go(View::Thing(one));
                continue;
            }
            let names: Vec<_> = to.iter().filter_map(|id| desk.thing(*id)).map(|it| it.name.clone()).collect();
            desk.back_for(of, &names.iter().map(String::as_str).collect::<Vec<_>>(), &words);
            all.extend(desk.take());
        }
    }
    all
}

/// Whether a message can be sent again, and whether it can be taken back.
fn said(desk: &Desk, thread: ThingId, item: ItemId) -> Option<(bool, bool, bool)> {
    if let Some(it) = desk.said_waiting(thread).into_iter().find(|it| it.item == item) {
        return Some((false, it.changes, it.now));
    }
    let all = desk.talk(thread).rev().filter(|row| row.id.item == item);
    all.filter_map(|row| if let Is::Said(m) = row.is { Some((m.again, m.back, m.now)) } else { None }).next()
}

/// Whether this is a message of an agent that nobody heard yet.
fn cancels(desk: &Desk, thread: ThingId, item: ItemId) -> bool {
    desk.talk(thread).rev().any(|row| matches!(&row.is, Is::Passed { all, .. } if all.iter().flat_map(|it| &it.late).any(|it| it.id == item && it.to == thread)))
}

/// All that agents said to each other in the work of this session, the oldest first, as far as it is here.
fn letters(desk: &Desk, thread: ThingId) -> Option<Value> {
    desk.last_letter(thread)?;
    let work = desk.work_of(thread);
    let (trace, began) = (desk.trace(work).filter(|it| it.many() > 0)?, desk.thing(work)?.made);
    let all = trace.letters().map(|it| {
        let note = if it.is == Arrived::Waits { "No reply yet" } else { it.stands() };
        json!({"id":it.id, "answer":it.answer, "at":words::into_it(it.at - began), "between":desk.between(&it, None), "of":[it.from, it.to], "says":it.line, "note":note,
            "item":it.place.1, "there":desk.thing(it.place.0).is_some()})
    });
    let says = format!(
        "{}{} {}",
        trace.many(),
        if trace.older { "+" } else { "" },
        if trace.many() == 1 && !trace.older { "message" } else { "messages" }
    );
    let mut who: Vec<ThingId> = vec![];
    for id in trace.letters().flat_map(|it| [it.from, it.to]) {
        if !who.contains(&id) {
            who.push(id);
        }
    }
    // Between two there is nothing to choose.
    let who = who.iter().filter(|_| who.len() > 2).map(|id| (id, desk.name_then(*id, ""))).collect::<Vec<_>>();
    Some(json!({"says":says, "older":trace.older, "who":who, "all":all.collect::<Vec<_>>()}))
}

/// Whether these are words for the helper in front, which wait in the session that it helps.
fn told(desk: &Desk, thread: ThingId, item: ItemId) -> bool {
    let here = desk.front().thing().filter(|id| desk.thing(*id).is_some_and(|it| it.inside && it.from == Some(thread)));
    here.is_some_and(|id| may(desk, thread) == May::Ask && desk.waits_to_be_told(id).iter().any(|it| it.0 == item))
}

/// Whether this question still stands, and whoever is here may answer it.
fn answers(desk: &Desk, thread: ThingId, ask: AskId) -> bool {
    let open = |q: &Question| q.open && q.id == ask && (q.wants.is_none() || desk.nova().is_some());
    may(desk, thread) == May::Ask && desk.questions(thread).iter().any(open)
}

fn answer(desk: &mut Desk, thread: ThingId, ask: AskId, picks: &[u32]) -> bool {
    if !answers(desk, thread, ask) {
        return false;
    }
    let questions = desk.questions(thread);
    let Some(q) = questions.iter().find(|q| q.id == ask) else { return false };
    let choice = match (&q.wants, picks) {
        (_, [0]) if q.sessions => Answer::Picked(vec![1]),
        _ if q.sessions => return false,
        (Some(_), [0]) => Answer::Allow,
        (Some(_), [1]) => Answer::Deny,
        (Some(_), [2]) if q.always.is_some() => Answer::AllowAlways,
        (None, all)
            if (all.len() == 1 || q.many && !all.is_empty()) && all.iter().all(|i| (*i as usize) < q.choices.len()) =>
        {
            Answer::Picked(all.into())
        }
        _ => return false,
    };
    desk.answer(thread, ask, choice);
    true
}

/// The list of old sessions is in the window alone, so here only the no is a choice.
const IN_THE_WINDOW: &str = "Choose them in Nova on the computer they're on.";

fn question(q: &Question<'_>) -> Value {
    let (choices, notes): (Vec<_>, Vec<_>) = match (&q.wants, q.open) {
        (_, false) => (vec![], vec![]),
        _ if q.sessions => q.choices.iter().skip(1).map(|c| (c.label.as_str(), c.note.as_str())).unzip(),
        (Some(_), true) => (vec![words::ALLOW, words::DENY], vec![]),
        (None, true) => q.choices.iter().map(|c| (c.label.as_str(), c.note.as_str())).unzip(),
    };
    let why = match () {
        () if q.sessions && q.open => IN_THE_WINDOW,
        () if q.needs || q.signs_in => q.why,
        () => "",
    };
    // The question alone. Its reason only where that says in which window and on which computer, or as whom.
    json!({"ask":q.id, "text":q.text, "why":why, "choices":choices, "notes":notes, "many":q.many,
        "always":q.always, "own":if q.free { words::OWN_WORDS } else { words::INSTEAD },
        "wants":q.wants.as_ref().map(|line| line.whole), "note":q.answer})
}

fn left(desk: &Desk, line: &Left) -> Option<Value> {
    Some(match *line {
        Left::Default { asks, failed, open, .. } => {
            let end = words::in_group(asks, failed, desk.in_default());
            json!({"default":true, "asks":asks, "failed":failed, "open":open, "end":end})
        }
        Left::Group(i) => {
            let g = desk.group(i)?;
            let end = words::in_group(g.asks, g.failed, g.count as u32);
            json!({"group":g.name, "own":g.own, "asks":g.asks, "failed":g.failed, "open":g.open, "end":end})
        }
        Left::One(thread) | Left::In(thread) => json!({"thread":thread}),
        Left::More(n) => json!({"more":n}),
        Left::MoreFolders(n) => json!({"folders":n}),
    })
}

fn thread(desk: &Desk, id: ThingId) -> Option<Value> {
    let view = thread_view(desk, id)?;
    #[cfg(test)]
    MADE.set((MADE.get().0 + 1, MADE.get().1));
    let look = desk.look(view);
    let (entry, thing) = (desk.entry(id), desk.thing(id));
    let sign = if desk.waits(id) { Sign::NeedsYou } else { look.sign };
    // Its light in the list, and the word at its end, as in the window.
    let state = match sign {
        Sign::NeedsYou => "asks",
        Sign::Works(_) => "working",
        Sign::New => "fresh",
        Sign::Stopped => "stopped",
        Sign::Waits => "waits",
        Sign::Limit => "limit",
        Sign::Seen | Sign::None => "idle",
    };
    let stands = entry.as_ref().map_or("", |it| it.stands(sign));
    // Where it works. Nowhere: then what it does has that line.
    let begun = || first_line(desk.paper(id).text).chars().take(80).collect();
    let line = entry.as_ref().map_or_else(begun, |it| match it.project {
        "" | words::NO_PROJECT => it.line.clone(),
        project => project.to_owned(),
    });
    // How many help never gives way to a long name of the project.
    let helpers = Some(desk.helpers(id) as usize).filter(|n| *n > 0).map(|n| words::many(n, "helper", "helpers"));
    let line = if helpers.is_some() && entry.as_ref().is_some_and(|it| it.project == words::NO_PROJECT) {
        String::new()
    } else {
        line
    };
    Some(
        json!({"id":id, "name":look.name, "helpers":helpers, "state":state, "stands":stands, "new":matches!(view, View::New(_)),
        "pinned":thing.is_some_and(|t|t.pinned), "settled":thing.is_some_and(|t|t.settled),
        "in":thing.and_then(|t|t.group.as_ref()), "since":entry.as_ref().and_then(|r| r.since),
        "line":line, "project":entry.as_ref().map(|r| r.project).filter(|it| *it != words::NO_PROJECT),
        "then":thing.filter(|t| t.settled).map(|t| t.put_away()).or(entry.as_ref().map(|r| r.touched)), "seen":entry.as_ref().and_then(|r| r.seen), "far":entry.as_ref().map(|r| &r.nick), "made":entry.as_ref().map(|r| r.made.key())}),
    )
}

fn routine(it: &Routine) -> Value {
    let went = |came: &Came| match came {
        Came::Done(said) if !said.is_empty() => "did",
        Came::Wrong(_) => "wrong",
        _ => "",
    };
    let runs: Vec<_> = it.runs.iter().take(14).map(|run| (went(&run.came), words::came(&run.came))).collect();
    json!({"id":it.id, "revision":it.rev.to_string(), "name":it.called(), "what":it.what, "when":words::due(&it.when),
        "next":it.next, "paused":it.paused.is_some(), "runs":runs})
}

/// The plan of a thread, or the list that its agent keeps for itself: to be read, started and answered here.
#[derive(Serialize)]
struct Plan {
    /// Above the box, and for who does not see the circles.
    line: String,
    heard: String,
    marks: Vec<&'static str>,
    title: String,
    why: String,
    steps: Vec<Step>,
    foot: Said,
}

#[derive(Default, Serialize)]
struct Step {
    id: Option<StepId>,
    state: &'static str,
    /// Its name, and all of its words when these are more.
    words: String,
    whole: String,
    done_when: String,
    lines: Vec<Said>,
}

/// A line, the thread that it is about, and what can be pressed at its end.
#[derive(Serialize)]
struct Said {
    text: String,
    thread: Option<ThingId>,
    acts: Vec<(&'static str, DoPlan)>,
}

impl Plan {
    fn has(&self, act: &DoPlan) -> bool {
        let lines = self.steps.iter().flat_map(|step| &step.lines).chain([&self.foot]);
        lines.flat_map(|line| &line.acts).any(|(_, it)| it == act)
    }
}

fn plan(desk: &Desk, thing: ThingId) -> Option<Plan> {
    desk.nova()?;
    let whole = |doing: &Doing, title: &str, why: &str, steps, text, acts| Plan {
        line: doing.says.clone(),
        heard: doing.heard(),
        marks: doing.circles().map(Far::words).collect(),
        title: title.into(),
        why: why.into(),
        steps,
        foot: Said { text, thread: None, acts },
    };
    let Some(it) = desk.plan(thing) else {
        let doing = desk.doing(thing)?;
        let (list, _) = desk.own_list(thing)?;
        let one = |(far, words): &(Far, String)| Step { state: far.words(), words: words.clone(), ..Step::default() };
        let done = doing.steps.iter().filter(|(far, _)| *far == Far::Done).count();
        let done = format!("{} done", words::plan(done, doing.steps.len()));
        let steps = doing.steps.iter().map(one).collect();
        let take = vec![(words::MAKE_PLAN, DoPlan::Take { thing, list })];
        return Some(whole(&doing, words::OWN_LIST, "", steps, done, take));
    };
    let doing = Doing::of(it)?;
    let one = |(at, step): (usize, &nova_model::plans::Step)| {
        let (id, far) = (step.id, far(step));
        let lines = desk.under(it, at).into_iter().filter_map(|mut one| {
            if one.of == "now" && far == Far::ToCome && step.by != By::Here {
                // In one sentence: who does it, and when.
                let [who, _] = desk.step_by(it, step);
                let when = one.says.get(..1).map(|first| format!(", {}{}", first.to_lowercase(), &one.says[1..]));
                one.says = who + &when.unwrap_or_default();
            }
            let thread = one.to.filter(|to| *to != thing);
            (!one.says.is_empty() || !one.acts.is_empty()).then_some(Said { text: one.says, thread, acts: one.acts })
        });
        let lines = lines.collect();
        Step {
            id: Some(id),
            state: match far {
                _ if step.proposed() => "proposed",
                Far::Works if step.thing.is_some_and(|it| desk.waits_for_plan(it).is_some()) => {
                    "waiting for the plan limit to reset"
                }
                far => far.words(),
            },
            words: called(&step.words),
            whole: if called(&step.words) == step.words.trim() { String::new() } else { plain(&step.words) },
            done_when: if step.state == State::Done { String::new() } else { plain(&step.done_when) },
            lines,
        }
    };
    let start = it.can_start().then(|| ("Start", it.start()));
    let stop = goes(it).then_some((words::STOP, DoPlan::Stop { thing, step: None, seen: None }));
    let steps = it.steps.iter().enumerate().map(one).collect();
    Some(whole(
        &doing,
        &plain(&it.title),
        &plain(&it.why),
        steps,
        plan_says(it),
        stop.into_iter().chain(start).collect(),
    ))
}

/// The commands that run in the turn, and those that only run on: these are no helpers.
fn runs(desk: &Desk, thread: ThingId) -> Option<Value> {
    if inside(desk, thread) {
        return None;
    }
    let front = desk.commands(thread).into_iter().map(|it| json!({"call":it.id, "is":words::short(&Tool::Run, it.is), "stops":!it.stops && !it.stays, "note":if it.stops { words::STOPPING } else if it.stays { words::of_note(NOT_ENDED) } else { "" }}));
    let behind = desk.helping(thread).into_iter().filter_map(|it| {
        let (call, stops) = it.runs?;
        let note = if stops {
            words::STOPPING
        } else if it.line == NOT_ENDED {
            words::of_note(NOT_ENDED)
        } else {
            ""
        };
        Some(json!({"call":call, "is":it.does, "since":it.since, "stops":!stops && it.away.is_none(), "note":note}))
    });
    let (front, behind): (Vec<_>, Vec<_>) = (front.collect(), behind.collect());
    let says = match behind.len() {
        0 => None,
        1 => Some("1 runs".to_owned()),
        n => Some(format!("{n} run")),
    };
    (!front.is_empty() || says.is_some()).then(|| json!({"front":front, "behind":behind, "says":says}))
}

/// Who helps, needs you first, and one line for all of them: "3 at work". Nothing when all are done and the session has gone on.
fn helping(desk: &Desk, thread: ThingId) -> Option<Value> {
    let all: Vec<_> = desk.helping(thread).into_iter().filter(|it| it.runs.is_none()).collect();
    if all.is_empty()
        || !all.iter().any(|it| it.stays(thread)) && desk.at_work(thread).is_none_or(|it| it.1 != words::WAITS)
    {
        return None;
    }
    let (needs, ends, says) =
        (all.iter().filter(|it| it.asks).count(), words::Ends::helpers(&all), words::in_short(&all));
    let [broke, halted] = [ends.broke(), ends.halted()].map(|it| it.filter(|it| *it != says));
    let since = all.iter().filter(|it| it.took.is_none() && it.away.is_none()).map(|it| it.since).min();
    Some(
        json!({"says":says, "broke":broke, "halted":halted, "failed":ends.failed > 0, "done":ends.done(), "asks":needs > 0, "since":since, "ran":desk.all_ran_on(thread), "all":crew(desk, thread, all)}),
    )
}

/// Each of them for a sheet on the page, who needs the person first.
fn crew(desk: &Desk, thread: ThingId, mut all: Vec<Helper>) -> Vec<Value> {
    let now = desk.now();
    Helper::in_order(&mut all, now);
    let once = desk.all_ran_on(thread).is_some();
    let of = |it: &Helper| {
        // Where it ran, unless one line says it for all.
        let ran = it.thing.filter(|id| !once && *id != thread).and_then(|id| desk.where_it_ran(id)).map(|it| it.says);
        let stands = match it.fares(now) {
            _ if it.asks => "asks",
            Fares::Stopped { failed: true } => "stopped",
            Fares::Stopped { .. } | Fares::Aside => "halted",
            Fares::Done | Fares::Needs if it.fresh => "fresh",
            Fares::Done | Fares::Needs => "seen",
            Fares::Quiet | Fares::Waits => "waits",
            Fares::Works => {
                if it.away.is_some() {
                    "waits"
                } else {
                    "working"
                }
            }
        };
        let there = it.thing.filter(|id| *id != thread && desk.thing(*id).is_some());
        // One that is decided stands in the block of the talk without them.
        let next = there.and_then(|id| owned(desk, id)).filter(|t| t.undecided()).map_or(&[][..], |_| it.next(thread));
        // One with a turn of its own is stopped as in the Inbox.
        let own = there.filter(|id| it.took.is_none() && it.away.is_none() && !inside(desk, *id));
        json!({"thread":there, "name":it.does, "agent":it.agent, "role":it.role, "part":it.part, "gone":it.away.is_some(), "state":stands, "says":does(it), "ran":ran, "since":it.since,
            "took":it.took.map(words::clock), "call":ends(desk, it).filter(|_| it.away.is_none()), "turn":own, "next":next, "stopping":it.runs.is_some_and(|it| it.1)})
    };
    all.iter().map(of).collect()
}

/// What it does now or what came of it, in words.
fn does(it: &Helper) -> String {
    match it.took {
        _ if let Some(who) = &it.away => who.says(),
        _ if it.fares(0) == Fares::Aside => words::ASIDE.into(),
        None if it.asks => words::sign(Sign::NeedsYou).into(),
        None if it.line.is_empty() && it.fares(0) == Fares::Waits => "Waiting".into(),
        _ if it.runs.is_some() => if it.line == NOT_ENDED { words::of_note(NOT_ENDED) } else { "Still running" }.into(),
        _ if !it.line.is_empty() => it.line.clone(),
        None => words::AT_WORK.into(),
        _ if it.failed => "Failed".into(),
        _ => "Done".into(),
    }
}

/// What is said to a helper goes through its session, and can wait there.
fn helper(desk: &Desk, id: ThingId) -> Option<Value> {
    let (it, from) = (desk.helper(id).filter(|_| inside(desk, id))?, desk.thing(id)?.from);
    let waits = if it.took.is_none() { "Sends when it's done" } else { "Queued" };
    let told =
        desk.waits_to_be_told(id).into_iter().map(|(item, says)| json!({"item":item, "says":says, "note":waits}));
    Some(json!({"from":from, "told":told.collect::<Vec<_>>()}))
}

/// What the agent does this second: since when, in words, and of which kind that is, or that it waits for its plan.
fn at_work(desk: &Desk, id: ThingId) -> Option<(nova_model::Ms, String, &'static str)> {
    let kind = |shape| match shape {
        Shape::Think => "think",
        Shape::Read => "read",
        Shape::Write => "write",
        Shape::Run | Shape::Helpers => "run",
    };
    if let Some(it) = desk.helper(id).filter(|_| inside(desk, id)) {
        return (it.took.is_none() && it.away.is_none()).then(|| (it.since, does(&it), "run"));
    }
    let (since, says) = desk.at_work(id)?;
    let shape = match says.as_str() {
        // Nobody works, and that can be so for days.
        _ if desk.waits_for_plan(id).is_some() => "limit",
        words::WRITES => "write",
        words::WAITS | words::AT_WORK | words::THINKING => "think",
        says if words::tries(says) => "think",
        _ => desk.around(id).now.map_or("run", |it| kind(it.0)),
    };
    // As in the window the time is that of the turn: a clock that began again with each thought would jump.
    let since = desk.began(id).filter(|_| shape != "limit").unwrap_or(since);
    Some((since, says, shape))
}

/// The models, as far as the list of them is open.
fn choosing(desk: &Desk) -> Option<Value> {
    let it = desk.choosing().filter(|it| desk.front().thing() == Some(it.thing))?;
    let alike = it.alike();
    let row = |row| {
        Some(match row {
            InList::Head(group) => json!({"head":it.head(group)}),
            // The page opens it as it does a line of older ones.
            InList::Provider(n) => {
                json!({"group":it.group_of_provider(n), "more":it.providers[n].named(), "open":it.is_open(n)})
            }
            InList::Unlisted => {
                let own = it.unlisted.as_ref()?;
                let says: Vec<_> = [own.name.as_str(), &own.says].into_iter().filter(|it| !it.is_empty()).collect();
                json!({"head":says.join(", ")})
            }
            // Nobody signs in from the phone. What is in the way stands there when there is nothing else.
            InList::Add => return None,
            InList::Other(n) => {
                let (name, says) = (&it.others[n].label, &it.others[n].says);
                json!({"head":if says.is_empty() { name.clone() } else { format!("{name}, {says}") }})
            }
            InList::Last(n) => {
                json!({"n":n, "name":it.all[n].name, "last":true, "title":it.title_alone(n), "on":it.chosen == Some(n)})
            }
            InList::Model(n) => {
                let title = if alike.contains(&n) { &*it.all[n].name } else { it.title(n) };
                json!({"n":n, "name":it.all[n].name, "title":title, "on":it.chosen == Some(n)})
            }
            InList::More(group) => json!({"group":group, "more":it.more(group), "open":it.is_unfolded(group)}),
        })
    };
    let efforts: Vec<_> = it.efforts().iter().map(|it| words::effort(it)).collect();
    Some(
        json!({"asks":it.asks, "rows":it.rows().into_iter().filter_map(row).collect::<Vec<_>>(), "efforts":efforts, "effort":it.effort,
            "for_new":desk.for_new().map(|_| format!("{} on this phone", words::FOR_NEW))}),
    )
}

/// Why the one that would answer here cannot.
fn lacks(desk: &Desk, id: ThingId) -> Option<String> {
    desk.retired(id).map(|it| it.0).or_else(|| desk.wrong(id).map(|it| it.says))
}

/// Where a new thread will work, and where else it could.
fn places(desk: &Desk) -> Option<Value> {
    let View::New(thread) = desk.front() else { return None };
    desk.nova()?;
    let (paper, all) = (desk.paper(thread), desk.own_computers());
    let one = |it: &nova_desk::Project| json!({"id":it.id, "name":it.name, "computer":it.computer, "folder":it.folder.map(words::short_path)});
    Some(
        json!({"project":paper.project.unwrap_or(words::NO_PROJECT), "computer":paper.computer.or(all.first().map(|it| it.1.name)),
        "projects":desk.projects().iter().map(one).collect::<Vec<_>>(),
        "computers":all.iter().map(|(n, it)| (n, it.name, &it.words, (it.reach == Reach::Away && it.words == words::AWAY).then_some(it.seen))).collect::<Vec<_>>()}),
    )
}

// The page echoes this string within one session. Bind the offer to the exact words in this box too.
fn draft_revision(rev: nova_model::Rev, text: &str) -> String {
    use std::hash::{DefaultHasher, Hasher};
    let mut local = DefaultHasher::new();
    local.write(text.as_bytes());
    format!("{rev}:{:016x}", local.finish())
}

/// What fits behind an `@` at the end of the words. The phone does not say where its caret is.
fn names(desk: &Desk, id: ThingId) -> Option<(usize, Vec<Offer>)> {
    desk.nova().filter(|_| !inside(desk, id))?;
    let text = desk.paper(id).text;
    desk.offers(id, text).filter(|it| text[it.0..].starts_with('@'))
}

/// The drawing before a row: what Nova can do has one of its own, and all else that of its kind.
fn sign(it: &Offer) -> String {
    let own = if let Offered::Named(what) = &it.is { does::chosen(what) } else { None };
    own.map_or_else(|| it.group.to_lowercase(), |it| it.0.to_owned())
}

/// Other words that were typed for this thread on another device.
fn also(desk: &Desk, id: ThingId) -> Option<Value> {
    let it = desk.also(id)?;
    let text = desk.paper(id).text;
    let here_too = !text.trim().is_empty();
    let first: String = it.text.split_whitespace().take(40).collect::<Vec<_>>().join(" ");
    let mut ways = vec![("take", words::TAKE_IT), ("both", words::BOTH), ("leave", words::NOT_NOW)];
    ways.retain(|(with, _)| here_too || *with != "both");
    Some(
        json!({"draft":it.id, "rev":draft_revision(it.rev, text), "on":words::typed_on(&it.on, here_too), "text":first, "ways":ways}),
    )
}

/// All that the page shows, with what is the same as in the last one taken from there.
pub fn picture(desk: &Desk, last: &mut Pictures) -> Picture {
    let computers = desk.computers();
    let reach = match computers.first().map(|computer| computer.reach) {
        Some(Reach::Here) => "Here",
        Some(Reach::Coming) => "Connecting",
        _ => "Away",
    };
    // Of one that only does not answer nobody knows that it is away. The word for it is for people, and `reach` for the page.
    let silent = computers.first().is_some_and(|it| it.reach == Reach::Away && it.words == words::SILENT);
    let current = desk.front().thing();
    let owner = desk.nova().is_some();
    let allowed = current.map_or(May::Read, |id| may(desk, id));
    let shared = current.and_then(|id| desk.company(id));
    let guest = shared.is_some_and(|r| r.me.is_some()) && computers.first().is_some_and(|c| c.room);
    let room = (!owner || shared.is_some()).then_some(allowed);
    let people = shared.map(|r| {
        let mut names = vec![json!({"name":r.owner.name, "me":r.me.is_none(), "role":"owner"})];
        names.extend(r.guests.iter().map(|g| json!({"name":g.who.name, "me":r.me==Some(g.who.id), "role":g.may})));
        names
    });
    let (threads, settled) = last.threads(desk);
    let (around, helps) = (current.map(|id| desk.around(id)), current.and_then(|id| helping(desk, id)));
    let rows = current.map(|id| last.rows(desk, id, allowed)).unwrap_or_default();
    let rest = json!({
        "computer":computers.first().map(|c|c.name), "made":computers.first().map(|c|c.made.key()), "status":computers.first().map(|c|&c.words),
        // For the sign of one that is away: the short name, what it is, and when it was here last. A guest hears nothing of that.
        "which":desk.own_computers().first().filter(|_| owner).map(|(at, c)| json!({"nick":desk.nick(*at), "made":c.made.key(), "seen":c.seen})),
        "owner":owner, "room":room, "people":people, "guest":guest,
        "unsent":guest && current.is_some_and(|id|unsent(desk,id)),
        "model":current.filter(|id|owner && !inside(desk, *id)).map(|id| desk.pick_words(id)),
        "lacks":current.filter(|id|owner && !inside(desk, *id)).and_then(|id| lacks(desk, id)),
        "routines":desk.nova().map(|_|desk.routines().into_iter().map(routine).collect::<Vec<_>>()),
        "reach":reach, "silent":silent, "left":desk.left().iter().filter_map(|line|left(desk,line)).collect::<Vec<_>>(),
        "current":current, "helper":current.and_then(|id| helper(desk, id)),
        "running":current.and_then(|id|desk.thing(id)).is_some_and(|t|if t.inside { desk.stops_helper(t.id).is_some() } else { matches!(t.mark, Mark::Working{..} | Mark::Asks) }),
        // It rests, and what it waits for can be ended.
        "ends":current.is_some_and(|id| desk.can_stop(id) && desk.thing(id).is_some_and(|t| !t.inside && !t.busy())),
        "draft":current.map(|id|desk.paper(id).text).unwrap_or(""),
        "away":current.filter(|_| owner).and_then(|id| away(desk, id)),
        "also":current.and_then(|id| also(desk, id)),
        "names":current.and_then(|id| names(desk, id)).map(|(_, all)| json!(all.iter().map(|it| (sign(it), &it.name, &it.about, &it.group, it.touched)).collect::<Vec<_>>())),
        "choosing":choosing(desk), "asksWho":current.is_some() && desk.asks_who() == current, "places":places(desk),
        "plan":current.and_then(|id| plan(desk, id)),
        // One that only waits for its helpers has their line and no second one.
        "now":current.filter(|id| helps.is_none() || !desk.waits_for_helpers(*id)).and_then(|id| at_work(desk, id)),
        "later":current.filter(|id| owner && !inside(desk, *id)).and_then(|id| desk.goes_on_later(id)).map(|(id, says)| (id, says, words::DO_NOT)),
        "helping":helps,
        "runs":current.filter(|_| owner).and_then(|id| runs(desk, id)),
        "letters":current.and_then(|id| letters(desk, id)),
        "older":around.as_ref().is_some_and(|a|a.older),
        // A turn that is over and still open, and whether another has begun behind it.
        "over":current.and_then(|id| desk.ends_from(id).map(|from| (from, desk.went_on(id, from)))),
        "memory":around.and_then(|a|a.memory).map(|it|(it.used,it.all)).filter(|&(_,total)|owner && total>0),
    });
    let Value::Object(rest) = rest else { unreachable!("an object is made above") };
    Picture { rest, threads, settled, rows }
}

/// Where somebody is in this talk. Nothing that is done folds under a hand, and a turn that is over does when the page says
/// that its time is there.
pub fn reads(desk: &mut Desk, thread: ThingId, above: bool, held: bool, rests: Option<f64>) {
    desk.reads_above(thread, above);
    // What is over when the talk opens is in its line from the first picture. From then on a turn stays open until its time.
    if desk.steps_from(thread) == Some(u64::MAX)
        && let Some(from) = desk.stands_from(thread, 0)
    {
        desk.stand(thread, from);
    }
    desk.hand_at(
        thread,
        if above {
            Hand::Above
        } else if held {
            Hand::Holds
        } else {
            Hand::Away
        },
    );
    if let Some(from) = desk.ends_from(thread).filter(|from| rests == Some(*from as f64)) {
        desk.stand(thread, from);
    }
}

/// Those that the page shows as put away, the last one first.
fn settled(desk: &Desk) -> Value {
    let is = |id: &ThingId| desk.thing(*id).is_some_and(|it| it.settled && matches!(it.kind, Kind::Thread { .. }));
    json!(desk.put_by().into_iter().filter(is).collect::<Vec<_>>())
}

/// All of it made from nothing. The tests and the player of nova-play ask for it, the page itself never does.
#[allow(dead_code)]
pub fn view(desk: &Desk) -> Value {
    picture(desk, &mut Pictures::default()).whole()
}

// A small reading copy, never fed to the desk. A guest has no main agent, hence no copy.
type Page<'a, Line> = (u8, ThingId, ThingId, &'a str, Vec<Line>);
type Line<'a> = (nova_model::ItemId, bool, Option<&'a str>, &'a str);

fn reading(bytes: &[u8]) -> Option<Page<'_, Line<'_>>> {
    if bytes.first() == Some(&1) {
        // The old bit meant somebody spoke. It could have been another person in the room.
        type Earlier<'a> = (nova_model::ItemId, bool, &'a str);
        let ((1, owner, thread, title, lines), []) = postcard::take_from_bytes::<Page<Earlier>>(bytes).ok()? else {
            return None;
        };
        let lines = lines.into_iter().map(|(id, _, text)| (id, false, None, text)).collect();
        return Some((1, owner, thread, title, lines));
    }
    let (page @ (2, ..), []) = postcard::take_from_bytes::<Page<Line>>(bytes).ok()? else { return None };
    Some(page)
}

fn capture(desk: &Desk, owner: ThingId, thread: ThingId) -> Option<Vec<u8>> {
    // Leave space for item ids and lengths.
    let mut room: usize = 120 << 10;
    let mut lines = Vec::new();
    for row in desk.talk(thread).rev().take(64) {
        let (mine, by, words) = match row.is {
            Is::Said(m) if m.note.is_none() => {
                (*m.by == Who::Me && m.by_nova.is_none(), talk::from(desk, m.by), m.text)
            }
            Is::Words { text, live: false } | Is::Head { says: text, .. } => (false, None, text),
            _ => continue,
        };
        let Some(left) = room.checked_sub(by.map_or(0, str::len)).filter(|left| *left > 0) else { break };
        let words = &words[words.ceil_char_boundary(words.len().saturating_sub(left))..];
        room = left - words.len();
        lines.push((row.id.item, mine, by, words));
    }
    lines.reverse();
    let name = desk.look(View::Thing(thread)).name;
    let page: Page<Line> = (2, owner, thread, &name[..name.floor_char_boundary(1024)], lines);
    let mut bytes = vec![0; (124 << 10) - room];
    let len = postcard::to_slice(&page, &mut bytes).ok()?.len();
    bytes.truncate(len);
    Some(bytes)
}

/// The same for the player of nova-play, which reads all of it each time.
#[allow(dead_code)]
pub fn whole_with_saved(desk: &Desk, saved: &mut Vec<u8>) -> (Value, bool) {
    let (screen, changed) = with_saved(desk, &mut Pictures::default(), saved);
    (screen.whole(), changed)
}

/// The copy holds what was said and is finished, also while the agent works on. Never combine it with a received page.
pub fn with_saved(desk: &Desk, last: &mut Pictures, saved: &mut Vec<u8>) -> (Picture, bool) {
    let mut screen = picture(desk, last);
    let View::Thing(thread) = desk.front() else {
        return (screen, false);
    };
    let Some(owner) = desk.nova() else { return (screen, false) };
    if desk.around(thread).loaded {
        if screen.rest["reach"] == "Here"
            && let Some(bytes) = capture(desk, owner, thread)
            && bytes != *saved
        {
            *saved = bytes;
            return (screen, true);
        }
    } else if let Some((_, who, which, name, lines)) = reading(saved)
        && who == owner
        && which == thread
        && !lines.is_empty()
        && (screen.rest["reach"] != "Here" || desk.thing(thread).is_some())
    {
        // A hard close can leave the saved list one thread behind the tab.
        if desk.thing(thread).is_none() {
            let line = json!({"id":thread, "name":name, "state":"idle", "line":"Saved messages"});
            Rc::make_mut(&mut screen.threads).insert(0, Rc::new(line));
        }
        // An outbox can already contain words, including a send that raced the previous shutdown.
        let known: std::collections::HashSet<_> = desk.talk(thread).map(|row| row.id.item).collect();
        let copy: Vec<_> = lines
            .into_iter()
            .filter(|(id, ..)| !known.contains(id))
            .map(|(id, mine, by, text)| {
                Rc::new(
                    json!({"id":id, "text":text, "by":mine.then_some("you"), "from":by, "md":!mine && by.is_none()}),
                )
            })
            .collect();
        screen.rows.splice(..0, copy);
        if screen.rest["reach"] == "Here" {
            screen.rest["reach"] = json!("Connecting");
        }
        screen.rest.insert("saved".into(), json!(true));
    }
    (screen, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_wait_on_the_phone_shows_no_finished_time() {
        let desk = Desk::open(Vec::new(), 0, [1; 16]);
        let mut row =
            nova_model::Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Thread { pick: None }, "Build".into(), 0);
        row.mark = Mark::Fresh;
        for serves in [false, true] {
            row.background = Some(nova_model::Background { count: 1, names: vec!["build".into()], serves });
            let took = serves.then_some(1000);
            let helper = |fresh| Helper { stands: Some((row.fares(0), None)), took, fresh, ..Helper::default() };
            let all = crew(&desk, ThingId::new(), vec![helper(true)]);
            assert_eq!(all[0]["state"], if serves { "fresh" } else { "waits" });
            // Once the person saw that it is done, its tick is quiet.
            let seen = crew(&desk, ThingId::new(), vec![helper(false)]);
            assert_eq!(seen[0]["state"], if serves { "seen" } else { "waits" });
            if !serves {
                assert!(all[0]["took"].is_null());
                assert_eq!(all[0]["says"], "Waiting");
            }
        }
    }

    #[test]
    fn explanations_distinguish_identical_phone_choices() {
        let choices = ["Closes at five", "Closes at six"]
            .map(|note| nova_model::Choice { label: "Sunday".into(), note: note.into() });
        let card = question(&Question {
            id: AskId::new(),
            text: "Which one?",
            why: "Closing time",
            wants: None,
            allows: false,
            always: None,
            choices: &choices,
            many: false,
            free: false,
            needs: false,
            sessions: false,
            signs_in: false,
            window: None,
            would: None,
            open: true,
            answer: None,
            yours: None,
            note: None,
        });
        assert!(choices.iter().all(|c| card.to_string().contains(&c.note)), "{:?}", card["choices"]);
        assert_eq!(card["notes"], json!(["Closes at five", "Closes at six"]));
    }

    /// A yes on the phone signs in too, so it says as whom there as in the window.
    #[test]
    fn a_sign_in_for_an_agent_says_as_whom_on_the_phone() {
        let choices = nova_model::SIGN_IN_MAY.map(|it| nova_model::Choice { label: it.into(), note: String::new() });
        let why = nova_model::sign_in_as(&["ada@shop.example".into()]);
        let card = question(&Question {
            id: AskId::new(),
            text: "Sign in to shop.example for Claude Code?",
            why: &why,
            wants: None,
            allows: false,
            always: None,
            choices: &choices,
            many: false,
            free: false,
            needs: false,
            sessions: false,
            signs_in: true,
            window: None,
            would: None,
            open: true,
            answer: None,
            yours: None,
            note: None,
        });
        assert_eq!(card["why"], "As ada@shop.example. It never sees the password.");
        assert_eq!(card["choices"], json!(["Once", "Always here", "No"]));
    }

    #[test]
    fn only_what_changed_goes_to_the_page() {
        let mut shown = None;
        let row = |id: u8, text: &str| json!({"id":id, "md":true, "live":true, "text":text});
        let view = |rows: Vec<Value>, draft: &str| Picture::of(json!({"draft":draft, "rows":rows, "plan":null}));
        let all = news(&mut shown, view(vec![row(1, "One"), row(2, "Two **is**")], ""), true);
        assert_eq!(all.as_object().unwrap().len(), 5, "all of it the first time, also what is nothing: {all}");
        assert_eq!(all["rows"]["fresh"][0]["html"], json!(["<p>One</p>\n"]));
        assert_eq!(all["rows"]["fresh"][0]["text"], Value::Null, "once, and not as its signs too");
        let mut next = |rows, draft| news(&mut shown, view(rows, draft), true);
        assert_eq!(next(vec![row(1, "One"), row(2, "Two **is**")], ""), json!({}));
        let grown = next(vec![row(1, "One"), row(2, "Two **is** more")], "");
        assert_eq!((&grown["rows"]["from"], &grown["rows"]["gone"]), (&json!(1), &json!(1)));
        assert_eq!(grown["rows"]["fresh"].as_array().unwrap().len(), 1, "only the one that grew: {grown}");
        let above = next(vec![row(0, "Older"), row(1, "One"), row(2, "Two **is** more")], "");
        assert_eq!((&above["rows"]["from"], &above["rows"]["gone"]), (&json!(0), &json!(0)));
        assert_eq!(above["rows"]["fresh"].as_array().unwrap().len(), 1, "what came above moves nothing: {above}");
        let short = next(vec![row(2, "Two **is** more")], "a");
        assert_eq!(short, json!({"draft":"a", "rows":{"from":0, "gone":2, "fresh":[]}}));
    }

    #[test]
    fn a_new_tab_cannot_leave_an_unknown_computer() {
        let mut desk = Desk::open(Vec::new(), 0, [1; 16]);
        desk.link("web");
        let thread = desk.new_tab(Strip::Agent);
        let command = json!({"action":"leave","thread":thread,"discard":true}).to_string();
        assert!(leave(&mut desk, &command).is_none());
        assert_eq!(desk.front().thing(), Some(thread));
    }

    /// The sign of a computer that is away needs its short name and since when. That is for its owner: a guest of a session
    /// there is told neither.
    #[test]
    fn only_the_owner_is_told_which_computer_is_away_and_since_when() {
        use nova_model::{Down, Host, HostId, Row, StartId, Thing, WorkspaceId};
        // Only what stands there counts: a part of the view may itself be called so.
        fn says_away(it: &Value) -> bool {
            match it {
                Value::String(it) => it.to_lowercase().contains("offline"),
                Value::Array(all) => all.iter().any(says_away),
                Value::Object(all) => all.values().any(says_away),
                _ => false,
            }
        }
        // Of one that only does not answer nobody knows that it is away, and nothing says so.
        for (owner, silent) in [(true, false), (false, false), (true, true), (false, true)] {
            let mut desk = Desk::open(Vec::new(), 1_750_000_000_000, [1; 16]);
            desk.link("web");
            let (nova, now) = (ThingId::new(), desk.now());
            let (name, system) = ("Mac Studio".to_owned(), "macos".to_owned());
            let host = Host { id: HostId::new(), name, system, laptop: false, made: None, version: "1".into() };
            desk.hear("web", Down::Welcome { protocol: nova_model::PROTOCOL, host, start: StartId::new(), nova });
            let it = Thing::new(nova, WorkspaceId::new(), Kind::Thread { pick: None }, "Nova".into(), now);
            let space = it.workspace;
            let runs = |name: &str, from| Thing {
                mark: nova_model::Mark::Working { work: nova_model::Work::Run },
                inside: from != None,
                from,
                ..Thing::new(ThingId::new(), space, Kind::Thread { pick: None }, name.into(), now)
            };
            let main = runs("Opening hours", None);
            let (thread, helps) = (main.id, runs("Check the addresses", Some(main.id)));
            let mut rows = vec![Row::Thing(main), Row::Thing(helps)];
            rows.extend(owner.then_some(Row::Thing(it)));
            desk.hear("web", Down::Rows { rev: 1, rows, anew: true });
            desk.go(View::Thing(thread));
            let _ = desk.take();
            desk.hear("web", Down::Items { thing: thread, rev: 1, items: vec![], older: Some(false), anew: true });
            let gone = if silent { nova_model::COMING } else { words::AWAY };
            desk.hear("web", Down::Bye { words: gone.into() });
            desk.time(if silent { now + 60_000 } else { now });
            let mut shown = view(&desk);
            let which = json!({"nick":"Studio", "made":"studio", "seen":now});
            assert_eq!((&shown["reach"], &shown["owner"]), (&json!("Away"), &json!(owner)));
            assert_eq!(shown["which"], if owner { which } else { Value::Null });
            let helps = &shown["helping"]["all"][0];
            let says = if silent { "Studio isn't responding" } else { "Studio is offline" };
            assert_eq!((&helps["gone"], &helps["says"]), (&json!(true), &json!(says)), "{shown}");
            let word = if silent { words::SILENT } else { words::AWAY };
            assert_eq!((&shown["silent"], &shown["threads"][0]["stands"]), (&json!(silent), &json!(word)), "{shown}");
            shown["reach"].take();
            assert_eq!(says_away(&shown), !silent, "{shown}");
        }
    }
}
