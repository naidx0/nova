//! What the person typed and what they asked to be done. Each thing has a slip: its draft, and every act about it that
//! has no answer yet. A slip is on the disk before its acts go out, and an act leaves it only with its answer.
//! Until then what was asked is laid over what the host said, so it shows at once.

use crate::services::request;
use crate::{
    Desk, HERE, Out, Reach, Show,
    chat::{Chat, State, Typed},
    control,
    drafts::Known,
    list::Project,
    places::{Strip, View},
    plans, routines,
    row::Is,
    servers, words,
};
use nova_model::{
    ALONG, Act, ActId, AgentInfo, AgentMay, Answer, AskId, Body, Came, Copying, Decided, Decision, DecisionId, Do,
    DoControl, Fares, How, Item, ItemId, JustHere, Kind, Lasting, Mark, Memory, MemoryId, Ms, NoCode, Outcome, Pick,
    Profile, Rights, Row, Said, Sent, Soon, Thing, ThingId, Up, Who, Work, Workspace, WorkspaceId,
    changes::DoChanges,
    files,
    plans::DoPlan,
    swarm::SwarmGoal,
    tools::{HELPER, NAMED, ROUTINE, helpers_in, is_for},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A thread was sent before anyone knew which workspaces there are.
const NOWHERE: WorkspaceId = WorkspaceId(Uuid::nil());
/// So often a computer hears that somebody still writes in a new tab.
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
    /// What was named with `@` since the box was empty. It goes along as long as it stands in the words.
    pub named: Vec<String>,
    pub notes: Vec<LineNote>,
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
    /// A refused return to the computer's usual rights still needs an answer before a team can retry.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reset_rights: bool,
    /// Kept on this window only, until the first measurement succeeds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team_setup: Option<(Box<SwarmGoal>, Ms)>,
    pub known: Known,
    pub acts: Vec<Sending>,
    /// Which computer it is for. Written down as its id, or as its road when it was never there yet.
    #[serde(skip)]
    pub h: usize,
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
    /// The link has it. It says it again by itself after a break.
    #[serde(skip)]
    pub said: bool,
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
                    | Act::Swarm { .. }
                    | Act::Nick { .. }
                    | Act::Face { .. }
                    | Act::Names { .. }
                    | Act::Renews { .. }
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

    /// Puts words back into the box, before what is typed there now. What they name with `@` is none that was attached.
    fn give_back(&mut self, text: &str, files: &[String]) {
        let files: Vec<_> = files.iter().filter(|it| !it.starts_with(HELPER)).cloned().collect();
        if text.is_empty() && files.is_empty() {
            return;
        }
        let stands =
            |it: &str| it.match_indices(['/', '\\']).any(|(at, _)| text.contains(&format!("@{}", &it[at + 1..])));
        let (named, files): (Vec<_>, Vec<_>) = files
            .into_iter()
            .partition(|it| it != ROUTINE && !it.starts_with(ALONG) && (it.starts_with(NAMED) || stands(it)));
        self.named.extend(named);
        self.text = if self.text.trim().is_empty() { text.into() } else { format!("{text}\n\n{}", self.text) };
        self.files.splice(0..0, files);
    }
}

/// An act about a computer itself rather than a row on it.
pub(crate) fn for_host(act: &Act) -> bool {
    matches!(act, Act::Rights(_) | Act::Account(_) | Act::Program { .. } | Act::Clear)
}

/// Worth nothing later, so it is never written down: it goes out now or not at all.
pub(crate) fn passes(act: &Act) -> bool {
    matches!(
        act,
        Act::Seen { .. }
            | Act::Stop { .. }
            | Act::StopCall { .. }
            | Act::Job { .. }
            | Act::SendNow { .. }
            | Act::Switch { .. }
            | Act::End { .. }
            | Act::Shorten { .. }
            | Act::NameAnew { .. }
            | Act::Plan(DoPlan::Stop { .. })
            | Act::Know(_)
    )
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
        (Act::Names { on, .. }, Row::Thing(thing)) => thing.unnamed = !on,
        (Act::Renews { on, .. }, Row::Thing(thing)) => thing.renews = *on,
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
        (Act::Settle { settled, .. }, Row::Thing(thing)) => thing.settle(*settled),
        (Act::Seen { .. }, Row::Thing(thing)) if thing.mark == Mark::Fresh => thing.mark = Mark::Seen,
        (Act::With { to, .. }, Row::Thing(thing)) => thing.with = *to,
        (Act::Copy { take: true, .. }, Row::Thing(Thing { copy: Some(it), background: None, lane: None, .. }))
            if it.is == Copying::There =>
        {
            (it.is, it.stuck) = (Copying::Goes(Who::Me), None);
        }
        (Act::CloseCopy { how, .. }, Row::Thing(Thing { copy: Some(it), .. })) => {
            if let Some(next) = how.next(it) {
                (it.is, it.stuck) = (next, None);
            }
        }
        (Act::Later { until, .. }, Row::Thing(thing)) if thing.mark == Mark::Asks => thing.times.later = *until,
        (Act::Say { text, files, pick, .. }, Row::Thing(thing)) => {
            thing.settled = false;
            thing.touched = thing.touched.max(at);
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
        (Act::Undo { .. }, Row::Decision(it)) if it.can_undo() => it.state = Decided::Open,
        _ => {}
    }
    Some(row)
}

impl Desk {
    // The person types.

    pub fn typed(&mut self, thing: ThingId, text: &str) {
        self.begins_to_type(thing);
        let new = self.thing(thing).is_none();
        let answers: Vec<_> =
            self.questions(thing).iter().flat_map(|q| q.choices).map(|it| it.label.to_lowercase()).collect();
        let slip = self.slip(thing);
        // Below the box of a new tab stands what Enter does with these words.
        let ways = new && slip.text != text;
        // The button sends or it does not. The letters themselves the window has already.
        let empty = text.trim().is_empty();
        let sends = slip.text.trim().is_empty() != empty;
        if sends && empty {
            slip.known.cleared();
        }
        // A link to a service that could help has a line over the box.
        let link = request(&slip.text) != request(text);
        // An answer is given by its number or its name, which shows.
        let gives = |text: &str| text.trim().parse::<u8>().is_ok() || answers.contains(&text.trim().to_lowercase());
        let gives = gives(&slip.text) || gives(text);
        // The plate says which time it understood.
        let plate = slip.files.iter().any(|it| it == ROUTINE);
        slip.text = text.into();
        if link || ways || gives || sends || plate {
            self.show(Show::Box(thing));
        }
        self.soon(thing);
        self.ask_names(thing);
    }

    /// The files that go with the next message.
    pub fn attach(&mut self, thing: ThingId, files: Vec<String>) {
        self.slip(thing).files = files;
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

    /// Who answers the next message here, and new threads on this computer.
    pub fn pick(&mut self, thing: ThingId, pick: Pick) {
        self.remember_pick(self.host_for(thing), &pick);
        self.stays(thing, &pick);
        let slip = self.slip(thing);
        slip.pick = Some(pick);
        slip.picked = true;
        self.soon(thing);
    }

    /// Somebody writes in a tab without a thread: the agent that would answer there starts now, so that it is ready for the
    /// first message. The computer hears it again as long as they write, and ends the program when it hears nothing more.
    fn soon(&mut self, thing: ThingId) {
        if self.slips.get(&thing.0).is_none_or(|s| s.text.trim().is_empty()) {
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

    /// The thread that this tab becomes when somebody presses Enter now, and on which computer.
    fn becomes(&self, thing: ThingId) -> Option<(usize, Soon)> {
        let text = &self.slips.get(&thing.0)?.text;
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
        let Some(slip) = self.slips.get(&thing.0).filter(|s| !s.is_empty()) else { return };
        if let Some(why) = self.team_blocks(thing, || {
            !slip.files.is_empty() || !slip.notes.is_empty() || !self.named(thing, &slip.text).is_empty()
        }) {
            return self.say_note(why);
        }
        let pick = self.message_pick(thing);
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
            if !self.begin(thing, Kind::Thread { pick: pick.clone() }, None) {
                return;
            }
            // It is that thread's own now.
            self.soon.take_if(|(_, it, _)| it.thing == thing);
        }
        let Some((h, _)) = self.thing_or_made(thing) else { return };
        if self.is_nova(thing) {
            self.back_read();
        }
        let item = ItemId(self.luck.id(self.now));
        let named = self.slips.get(&thing.0).map(|slip| self.named(thing, &slip.text)).unwrap_or_default();
        self.draft_sent(thing);
        let slip = self.slip(thing);
        slip.named.clear();
        let (mut text, mut files) = (std::mem::take(&mut slip.text), std::mem::take(&mut slip.files));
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
        // Also when nothing runs as far as this window knows: the engine may be at the message before this one.
        let how = how.unwrap_or(How::Now);
        if let Some(pick) = &pick {
            self.remember_pick(h, pick)
        }
        self.act_on(h, thing.0, Act::Say { thing, item, text, files, pick, how });
    }

    /// Keep the draft while a start is pending or when the team cannot hear it.
    fn team_blocks(&self, thing: ThingId, attached: impl FnOnce() -> bool) -> Option<&'static str> {
        if let Some((_, _, why)) = self.team_start(thing) {
            return Some(if why.is_some() { "Edit or dismiss the team first" } else { "The team is starting" });
        }
        let row = self.thing(thing)?;
        let board = if row.lane.is_some() {
            row.from
                .and_then(|id| self.thing(id))
                .and_then(|t| t.swarm.as_deref())
                .filter(|b| b.members.contains(&thing))
        } else {
            Some(row.swarm.as_deref()?)
        };
        if !self.here_for_team(thing) {
            return Some("The team is offline");
        }
        if self.stopping(thing)
            || row.lane.is_some() && (!row.busy() || row.from.is_some_and(|id| self.stopping(id)))
            || board.is_none_or(|it| {
                it.state != nova_model::swarm::State::Working
                    || it.tried >= it.attempts
                    || self.hosts[self.host_for(thing)].road.as_deref() == Some(crate::HERE) && self.now >= it.until
            })
        {
            return Some("The team has stopped taking messages");
        }
        attached().then_some("Send the team a plain message without files or notes")
    }

    /// A refused start still owns its check, limits and choice of agent. The chat draft is separate.
    pub fn team_start(&self, thing: ThingId) -> Option<(&SwarmGoal, Ms, Option<&str>)> {
        self.slips.get(&thing.0)?.acts.iter().find_map(|s| match &s.act {
            Act::Swarm { goal, .. } if !s.done => Some((goal.as_ref(), s.at, s.no.as_deref())),
            _ => None,
        })
    }

    pub(crate) fn measured(row: &Row) -> bool {
        matches!(row, Row::Thing(t) if t.swarm.as_ref().is_some_and(|b|
            b.best.is_some() || !b.active() && b.reason != Some(nova_model::swarm::Reason::Failed)))
    }

    pub fn can_edit_team(&self, thing: ThingId) -> bool {
        let Some(row) = self.thing(thing) else { return false };
        let Some((goal, _)) = self.slips.get(&thing.0).and_then(|s| s.team_setup.as_ref()) else { return false };
        row.swarm
            .as_ref()
            .is_some_and(|b| !b.active() && b.best.is_none() && b.reason == Some(nova_model::swarm::Reason::Failed))
            && goal.workspace == Some(row.workspace)
            && self.project(row.workspace).is_some_and(|p| p.folder.is_some())
            && self.host_of(row.workspace.0) == Some(self.host_for(thing))
            && self.here_for_team(thing)
            && !self.is_guest(thing)
    }

    /// Leave the failed session and its chat draft where they were. Only Start can run the check again.
    pub fn edit_team(&mut self, thing: ThingId) -> Option<(ThingId, Box<SwarmGoal>, Ms)> {
        if !self.can_edit_team(thing) {
            return None;
        }
        let (goal, at) = self.slips.get(&thing.0)?.team_setup.clone()?;
        let rights = self.own_rights(thing);
        let new = self.new_tab(Strip::Agent);
        self.choose_project(new, goal.workspace?);
        let slip = self.slip(new);
        slip.pick = goal.picks.first().cloned();
        slip.rights = rights;
        self.keep_slip(new.0, true);
        Some((new, goal, at))
    }

    fn here_for_team(&self, thing: ThingId) -> bool {
        self.hosts.get(self.host_for(thing)).is_some_and(|h| h.reach == Reach::Here && h.road.is_some())
    }

    /// Only a new draft or its own refused start can become a team.
    pub fn can_team(&self, thing: ThingId) -> bool {
        let fresh = self.places.holds(View::New(thing)) && !self.rows.contains_key(&thing.0);
        let retry = self.team_start(thing);
        let available = match retry {
            Some((goal, _, Some(_))) => {
                goal.workspace == self.project_of(thing)
                    && (fresh
                        || self.thing(thing).is_some_and(|t| {
                            t.swarm.is_none() && !t.busy() && matches!(t.kind, Kind::Thread { pick: None })
                        }))
            }
            Some(_) => false,
            None => fresh,
        };
        available
            && self.here_for_team(thing)
            && !self.is_nova(thing)
            && !self.is_guest(thing)
            && self.rights_of(thing) != Some(Rights::Reads)
            && self
                .project_of(thing)
                .and_then(|id| self.project(id))
                .is_some_and(|it| it.folder.is_some() && self.host_of(it.id.0) == Some(self.host_for(thing)))
            && (retry.is_some()
                || self
                    .slips
                    .get(&thing.0)
                    .is_none_or(|s| s.files.is_empty() && s.notes.is_empty() && self.named(thing, &s.text).is_empty()))
    }

    /// A retry writes the replacement and its rights in one go, without an empty draft in between.
    fn drop_team_start(&mut self, thing: ThingId) -> Option<usize> {
        let slip = self.slips.get_mut(&thing.0)?;
        let at = slip.acts.iter().position(|s| s.no.is_some() && matches!(s.act, Act::Swarm { .. }))?;
        self.acts.remove(&slip.acts.remove(at).id);
        Some(at)
    }

    pub fn dismiss_team_start(&mut self, thing: ThingId) {
        let Some(at) = self.drop_team_start(thing) else { return };
        let Some(slip) = self.slips.get_mut(&thing.0) else { return };
        slip.rights = None;
        slip.reset_rights = false;
        // A missing project can leave the entire start here, including the request to make a thread.
        if slip.acts[..at].iter().any(|s| !s.said && !s.done && matches!(s.act, Act::Make { .. })) {
            for s in slip.acts.extract_if(..at, |s| {
                !s.said && !s.done && matches!(s.act, Act::Make { .. } | Act::Group { .. } | Act::RightsHere { .. })
            }) {
                self.acts.remove(&s.id);
            }
        }
        self.keep_slip(thing.0, true);
        self.overlay(thing.0);
        self.show(Show::Box(thing));
    }

    pub fn begin_team(&mut self, thing: ThingId, mut goal: SwarmGoal) -> bool {
        let project = self.project_of(thing);
        if !self.can_team(thing) || goal.workspace.is_some() && goal.workspace != project {
            return false;
        }
        goal.workspace = project;
        let retry = self.team_start(thing).is_some();
        if retry && self.drop_team_start(thing).is_none() {
            return false;
        }
        if self.places.holds(View::New(thing)) {
            if !self.begin(thing, Kind::Thread { pick: None }, None) {
                return false;
            }
            self.soon.take_if(|(_, it, _)| it.thing == thing);
            // A rescued check can share its new tab with a separate chat draft.
            if !retry {
                self.draft_sent(thing);
                let slip = self.slip(thing);
                slip.text.clear();
                slip.named.clear();
            }
        } else {
            // A refused choice of rights must be accepted before a retry gets through.
            let h = self.host_for(thing);
            let slip = self.slip(thing);
            let rights = slip.rights.take();
            if std::mem::take(&mut slip.reset_rights) || rights.is_some() {
                self.note(h, thing.0, Act::RightsHere { thing, rights });
            }
        }
        let slip = self.slip(thing);
        slip.pick = None;
        slip.picked = false;
        let h = slip.h;
        self.act_on(h, thing.0, Act::Swarm { thing, goal: Box::new(goal) });
        true
    }

    /// The person is done with what the agent waited for. What stands in the box stays there.
    pub fn go_on(&mut self, thing: ThingId, words: &str) {
        self.generated(thing, words, vec![], false);
    }

    /// `waits`: also while a turn runs that would take it.
    fn generated(&mut self, thing: ThingId, words: &str, files: Vec<String>, waits: bool) -> bool {
        if let Some(why) = self.team_blocks(thing, || !files.is_empty()) {
            self.say_note(why);
            return false;
        }
        let Some((h, busy)) = self.thing_or_made(thing) else { return false };
        let item = ItemId(self.luck.id(self.now));
        let pick = self.message_pick(thing);
        let how = if busy && !waits { How::KeepDraftNow } else { How::KeepDraftNext };
        self.act_on(h, thing.0, Act::Say { thing, item, text: words.into(), files, pick, how });
        true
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
            let h = slip.h;
            self.send_off(h, thing.0);
        }
    }

    /// A file belongs to the computer that resolved it. Nova has no project to pass on, so choose
    /// the workspace there before the new tab can inherit one from another computer.
    pub(crate) fn start_from(&mut self, from: ThingId, new: ThingId, kind: Kind, name: &str) {
        if kind.file().is_some() {
            let Some((h, space)) = self.space_for(from) else { return };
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

    /// The project a new thread is made in, when it is not to be that of the tab it came from.
    pub fn choose_project(&mut self, thing: ThingId, project: WorkspaceId) {
        let h = self.host_of(project.0).filter(|h| *h != self.host_for(thing));
        let carry = h.is_some_and(|h| {
            self.last_pick(h).is_none()
                && self
                    .slips
                    .get(&thing.0)
                    .and_then(|s| s.pick.as_ref())
                    .is_some_and(|p| crate::models::offered(&self.hosts[h].agents, p))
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

    /// Where a new thread goes, and on which computer. Before a computer has said what is there, that can be nowhere yet.
    fn space_for(&mut self, thing: ThingId) -> Option<(usize, WorkspaceId)> {
        let first = self.host_for(thing);
        let listed = self.hosts.get(first)?.listed();
        let all = self.all_listed();
        let there = |s: &WorkspaceId| self.rows.contains_key(&s.0) || !all;
        match self.project_of(thing).filter(there).or_else(|| self.usual_space(first)) {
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
        // A measurement command was approved for one project only. Never move it to the fallback workspace.
        let new = self.slips.iter().filter_map(|(about, s)| Some((*about, s.h, s.acts.iter().find_map(made)?)));
        for (about, h, space) in new.collect::<Vec<_>>() {
            let at = self.space(space).map(|it| it.1);
            if at == Some(h) {
                continue;
            }
            if let Some(slip) = self.slips.get_mut(&about)
                && let Some(start) = slip.acts.iter_mut().find(|s| matches!(s.act, Act::Swarm { .. }))
            {
                if self.hosts[h].listed()
                    && !start.said
                    && !start.done
                    && start.no.is_none()
                    && let Act::Swarm { goal, .. } = &start.act
                {
                    start.no = Some("The team needs its original project.".into());
                    if slip.pick.is_none() {
                        slip.pick = goal.picks.first().cloned();
                    }
                    self.keep_slip(about, true);
                    self.show(Show::Box(ThingId(about)));
                }
                continue;
            }
            let (h, space) = match at {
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
        let says = |s: &Sending| matches!(s.act, Act::Say { item: i, .. } if i == item) && (s.no.is_some() || !s.said);
        let here = self.slips.get_mut(&thing.0).and_then(|slip| Some((slip.acts.iter().position(says)?, slip)));
        let Some((at, slip)) = here else {
            let back = self
                .chat(thing)
                .and_then(|c| c.item(item))
                .and_then(|it| match &it.body {
                    Body::Said(said) if !matches!(said.by, Who::Agent(_)) => {
                        Some((said.text.clone(), said.files.clone()))
                    }
                    _ => None,
                })
                .or_else(|| {
                    self.slips.get(&thing.0)?.acts.iter().find_map(|s| match &s.act {
                        Act::Say { item: i, text, files, .. } if *i == item => {
                            Some((words::said_with(text).0.into(), files.clone()))
                        }
                        _ => None,
                    })
                });
            let Some(h) = self.host_of(thing.0) else { return };
            self.note(h, thing.0, Act::TakeBack { item });
            if let Some(last) = self.slips.get_mut(&thing.0).and_then(|s| s.acts.last_mut()) {
                last.back = back;
            }
            self.send_off(h, thing.0);
            self.touch(thing, Some(item));
            return;
        };
        let back = slip.acts.remove(at);
        self.acts.remove(&back.id);
        if let Act::Say { text, files, pick, .. } = &back.act {
            if slip.pick.is_none() {
                slip.pick.clone_from(pick);
                slip.picked = false;
            }
            self.back_to(thing, words::said_with(text).0, files);
        }
        self.keep_slip(thing.0, true);
        self.overlay(thing.0);
        self.show(Show::Box(thing));
    }

    /// The last message that nobody has read yet comes back into the empty box. False when there is none.
    pub fn take_last_back(&mut self, thing: ThingId) -> bool {
        if self.paper(thing).text.trim() != "" || !self.paper(thing).files.is_empty() {
            return false;
        }
        let many = self.row_ids(thing).len();
        let own = |at: usize| match self.row(thing, at)?.is {
            Is::Said(it) if it.back && !matches!(it.by, Who::Agent(_)) => {
                self.row_ids(thing).nth(at).map(|(id, _)| id.item)
            }
            _ => None,
        };
        let Some(item) = (0..many).rev().find_map(own) else { return false };
        self.take_back(thing, item);
        true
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
            Sent::TakenBack | Sent::Taken => {
                self.back_to(item.thing, &said.text, &said.files);
                self.keep_slip(item.thing.0, true);
            }
            _ => {}
        }
    }

    /// Words that were taken back go where they were written: the box of the session, that of the helper they are for, or
    /// where one tells several.
    fn back_to(&mut self, thing: ThingId, said: &str, files: &[String]) {
        let Some((names, _)) = nova_model::to_helpers(said) else { return self.slip(thing).give_back(said, files) };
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
                self.slip(one).give_back(text, &[]);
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
        self.slip(thing).give_back(&format!("To {}: {words}", names.join(", ")), &[]);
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
        (it.id, it.seq, it.no, it.said) = (id, seq, None, false);
        self.acts.insert(id, thing.0);
        self.send_off(h, thing.0);
    }

    pub(crate) fn reaches(&self, thing: ThingId) -> bool {
        self.host_of(thing.0).is_some_and(|h| self.hosts[h].reach == Reach::Here)
    }

    pub(crate) fn stops_here(&mut self, thing: ThingId) -> bool {
        let here = self.reaches(thing);
        if !here {
            self.say_note(&words::no_stop(self.away_from(thing)));
        }
        here
    }

    /// "Send now": what waits for the turn goes into it, or that is stopped for it.
    pub fn send_now(&mut self, thing: ThingId, item: ItemId) {
        if self.stops_here(thing) {
            self.act(thing.0, Act::SendNow { item });
        }
    }

    /// Ends one command that runs, in the turn (`Command`) or behind it (`Helper::runs`).
    pub fn stop_call(&mut self, thing: ThingId, call: ItemId) {
        if self.stops_here(thing) {
            self.act(thing.0, Act::StopCall { thing, call });
        }
    }

    /// The worker may have made unmeasured edits since it posted the winning attempt.
    pub fn take_copy(&mut self, thing: ThingId) {
        if self.thing(thing).is_some_and(|t| t.lane.is_none()) {
            self.act(thing.0, Act::Copy { thing, take: true });
        }
    }

    pub fn close_copy(&mut self, thing: ThingId, how: nova_model::CloseCopy) {
        if self.thing(thing).and_then(|t| t.copy.as_deref()).and_then(|c| how.next(c)).is_some() {
            self.act(thing.0, Act::CloseCopy { thing, how });
        }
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
        if !self.stopping(thing) {
            // The last one first: each goes above what stands in the box.
            for item in self.chat(thing).map(Chat::unread).unwrap_or_default() {
                self.take_back(thing, item);
            }
            let end = self.chat(thing).and_then(Chat::last_end);
            self.stopped.insert(thing, (end, self.now, false));
            self.act(thing.0, Act::Stop { thing });
            self.show(Show::Box(thing));
        }
    }

    /// It did not stop: its program ends, and the talk stays.
    pub fn end_now(&mut self, thing: ThingId) {
        if self.stopping(thing) {
            self.act(thing.0, Act::End { thing });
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

    /// Whether a press on "Shorten now" would do something: its agent can, it rests, and something is in its memory.
    pub fn can_shorten(&self, thing: ThingId) -> bool {
        self.shortens(thing) && self.thing(thing).is_some_and(|it| !it.busy())
    }

    /// Its agent names it once more.
    pub fn name_anew(&mut self, id: ThingId) {
        self.act(id.0, Act::NameAnew { id });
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

    /// Own words are an answer to every question. Where a program takes only what it offers they are a no, and then what to do
    /// instead.
    pub fn answer_in_words(&mut self, thing: ThingId, ask: AskId, words: &str) {
        let Some(free) = self.questions(thing).iter().find(|q| q.id == ask).map(|q| q.free) else { return };
        let answer = if free { Answer::Words(words.into()) } else { Answer::Deny };
        self.act(thing.0, Act::Answer { ask, answer });
        if !free {
            self.say(thing, words);
        }
    }

    /// As if it was typed into the box of this talk. What stands there half written stays.
    pub fn say(&mut self, thing: ThingId, words: &str) {
        self.try_say(thing, words);
    }

    /// A quick reply stays in its field until a session accepts it, even if it must then wait.
    pub fn try_say(&mut self, thing: ThingId, words: &str) -> bool {
        if words.trim().is_empty() {
            return false;
        }
        if self.thing(thing).is_some_and(|t| t.inside) {
            return self.hands_on(&[thing], words).is_some();
        }
        let named = self.slips.get(&thing.0).into_iter().flat_map(|it| it.named.iter().rev());
        let files: std::collections::BTreeSet<_> = self.named_in(words, named).into_iter().map(|it| it.1).collect();
        self.generated(thing, words, files.into_iter().collect(), false)
    }

    /// What stands in the box of a helper that hears only its session goes there. A session that stands still until this
    /// helper is done could not pass it on, so there it waits and can be taken back. Says whether the session has it now.
    pub fn tell_helper(&mut self, helper: ThingId) -> bool {
        let text = self.paper(helper).text.trim().to_owned();
        if text.is_empty() || self.thing(helper).and_then(|t| self.thing(t.from?)).is_none() {
            return false;
        }
        let Some(has) = self.hands_on(&[helper], &text) else { return false };
        self.typed(helper, "");
        self.show(Show::Box(helper));
        has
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
                self.act(helper.0, Act::Settle { id: helper, settled: true });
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
    fn hands_on(&mut self, helpers: &[ThingId], text: &str) -> Option<bool> {
        // Those of one session that work, and those that are done, in the order they were chosen in.
        type Named = Vec<(ThingId, String)>;
        let mut all: Vec<((ThingId, bool), Named)> = vec![];
        for t in helpers.iter().filter_map(|id| self.thing(*id)) {
            let Some(from) = t.from else { continue };
            let (key, one) = ((from, t.busy()), (t.id, t.name.clone()));
            match all.iter_mut().find(|it| it.0 == key) {
                Some(it) => it.1.push(one),
                None => all.push((key, vec![one])),
            }
        }
        let mut now = (!all.is_empty()).then_some(true);
        for ((from, works), all) in all {
            let waits = works && self.chat(from).is_some_and(|it| all.iter().any(|(id, _)| it.stands_still_for(*id)));
            let names: Vec<_> = all.iter().map(|(_, name)| name.as_str()).collect();
            let files = all.iter().map(|(id, _)| format!("{HELPER}{id}")).collect();
            if self.generated(from, &nova_model::for_helpers(&names, works, text), files, waits) {
                now = now.map(|was| was && !waits);
            } else {
                now = None;
            }
        }
        now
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
            if self.team_start(thing).is_some() {
                let slip = self.slip(thing);
                slip.rights = None;
                slip.reset_rights = false;
            }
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
        self.act(id.0, Act::RenameWorkspace { id, name: name.into() });
    }

    /// It is not offered any more. Its threads stay.
    pub fn close_project(&mut self, id: WorkspaceId, closed: bool) {
        self.act(id.0, Act::CloseWorkspace { id, closed });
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
        self.act_on_sentence(computer, id, Act::Recall(Box::new(Memory { id, ..it })));
        id
    }

    /// The new thread on this empty page is to be on that computer, in its usual project.
    pub fn choose_computer(&mut self, thing: ThingId, computer: usize) {
        let space = match self.usual_space(computer) {
            Some(space) => space,
            None if self.hosts[computer].listed() => self.make_project(computer, words::FIRST_SPACE, None),
            None => return self.say_note(&words::not_known(&self.hosts[computer].name)),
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

    /// The person is done with it, or not after all. It leaves its tab, with the pages and terminals its agent opened.
    /// Nothing ends and nothing is deleted.
    pub fn settle(&mut self, id: ThingId, settled: bool) {
        if self.is_nova(id) {
            return;
        }
        let its = |t: &Thing| self.parent(t) == Some(id);
        let mut things: Vec<_> = self.rows.kin(id).filter(|t| settled && !t.settled && its(t)).map(|t| t.id).collect();
        // Also what was put away before and came back with a tab: alone it would stand beside nobody.
        let all: Vec<_> = self.rows.kin(id).filter(|t| its(t)).map(|t| t.id).chain([id]).collect();
        things.sort_unstable();
        things.push(id);
        if settled {
            let was = self.places.now;
            things.iter().for_each(|it| {
                self.places.behind.remove(it);
                self.places.watches.remove(it);
            });
            self.places.take_out(&all, false);
            self.begin_anew(was);
            self.stale = true;
        }
        things.into_iter().for_each(|id| self.act(id.0, Act::Settle { id, settled }));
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
        let team = slip.acts.iter().any(|s| !s.done && matches!(s.act, Act::Swarm { .. }));
        for sending in slip.acts.extract_if(.., |s| s.change() || team && !s.done && matches!(s.act, Act::Make { .. }))
        {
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
        let to = self.slip(new);
        to.give_back(&slip.text, &slip.files);
        (to.notes, to.named) = (slip.notes, slip.named);
        for sending in slip.acts.iter().rev() {
            if let Act::Say { text, files, .. } = &sending.act {
                to.give_back(nova_model::own_words(text), files);
            }
        }
        if let Some((goal, why)) = slip.acts.iter().find_map(|s| match &s.act {
            Act::Swarm { goal, .. } => Some((goal, s.no.as_ref()?)),
            _ => None,
        }) {
            to.project = goal.workspace;
            to.pick = slip.pick.or_else(|| goal.picks.first().cloned());
            to.rights = slip.rights;
            self.note(slip.h, new.0, Act::Swarm { thing: new, goal: goal.clone() });
            if let Some(start) = self.slip(new).acts.last_mut() {
                start.no = Some(why.clone());
            }
        }
        // First the new place, then the old one goes.
        self.keep_slip(new.0, true);
        self.throw_away(thing);
    }

    /// A new thread in front with these words in its box. Nothing goes out: the person says what to do with it.
    pub fn hand(&mut self, words: &str) {
        let new = self.new_tab(Strip::Agent);
        self.slip(new).give_back(words, &[]);
        self.keep_slip(new.0, true);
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
        let project = || self.host_of(self.project_of(thing)?.0);
        self.host_of(thing.0).or_else(project).unwrap_or_else(|| self.home())
    }

    /// It is on this computer, so its files are too.
    pub fn is_here(&self, thing: ThingId) -> bool {
        self.host_of(thing.0) == Some(self.home())
    }

    /// The place of this computer among them. Kept from the last time, they stand in any order.
    pub(crate) fn home(&self) -> usize {
        self.hosts.iter().position(|it| it.road.as_deref() == Some(crate::HERE)).unwrap_or(0)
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
        let (id, seq) = (ActId(self.luck.id(self.now)), self.next_seq());
        if let Act::Answer { ask, .. } = &act {
            self.refused.retain(|was, now| was != ask && *now != Some(*ask));
        }
        let follows = matches!(act, Act::Say { pick: None, .. }) && self.follows_thread(ThingId(about));
        let slip = self.slips.entry(about).or_insert_with(|| Slip { h, ..Slip::default() });
        // Typed before the computer was known.
        slip.h = h;
        slip.acts.push(Sending { seq, id, act, at: self.now, follows, no: None, back: None, said: false, done: false });
        self.acts.insert(id, about);
    }

    /// Writes down what was noted, shows it, and hands it out.
    pub(crate) fn send_off(&mut self, h: usize, about: Uuid) {
        if self.slips.get(&about).is_some_and(|s| s.acts.iter().any(|a| !a.said && !passes(&a.act))) {
            self.keep_slip(about, true);
        }
        self.overlay(about);
        self.hand_over(h);
        self.show(Show::Box(ThingId(about)));
    }

    /// Everything for this computer that the link does not have, in order.
    pub(crate) fn hand_over(&mut self, h: usize) {
        let Some(road) = self.hosts[h].road.clone().filter(|_| self.hosts[h].reach == Reach::Here) else { return };
        let mut due = vec![];
        let (known, all) = (!self.waits_for_agents(h), self.all_known());
        for (about, slip) in self.slips.iter_mut().filter(|(_, s)| s.h == h) {
            // Perhaps it is on another computer: see what is on each of them first.
            // One that is to be deleted does not show any more.
            let under = self.under.get(about).is_some_and(Option::is_some);
            let host_only = !slip.acts.is_empty() && slip.acts.iter().all(|s| for_host(&s.act));
            if !all && !under && !host_only && !self.rows.contains_key(about) {
                continue;
            }
            // Returning to the project does not retry a refused start without the person.
            if slip.acts.iter().any(|s| !s.said && !s.done && matches!(s.act, Act::Make { .. }))
                && slip.acts.iter().any(|s| s.no.is_some() && matches!(s.act, Act::Swarm { .. }))
            {
                continue;
            }
            // Sent before anyone said who can answer: it waits until then, and what comes after it too.
            let early = |s: &Sending| !known && s.needs_pick();
            let elsewhere = |id: &WorkspaceId| self.rows.get(&id.0).is_none_or(|r| r.h != h);
            let homeless = |s: &Sending| matches!(&s.act, Act::Make { workspace, .. } if elsewhere(workspace));
            // What its agent may do is settled before it hears anything more: an older engine says no to that.
            let mut asked = false;
            let mut settled = |s: &Sending| {
                let before = asked;
                asked |= !s.done && matches!(s.act, Act::RightsHere { .. });
                !before
            };
            let due_now = slip.acts.iter_mut().take_while(|s| !early(s) && !homeless(s)).take_while(|s| settled(s));
            for sending in due_now.filter(|s| s.no.is_none() && !s.said) {
                sending.said = true;
                let about = (!for_host(&sending.act)).then_some(*about);
                due.push((sending.seq, about, Do { id: sending.id, act: sending.act.clone() }));
            }
        }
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
            if let Some(pick) = usual.as_ref().filter(|_| self.last_pick(h).is_none()) {
                self.remember_pick(h, pick)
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

    pub(crate) fn done(&mut self, h: usize, id: ActId, outcome: Outcome) {
        let Some(about) = self.acts.get(&id).copied() else { return };
        let Some(slip) = self.slips.get_mut(&about) else { return };
        let Some(at) = slip.acts.iter().position(|s| s.id == id) else { return };
        if h != slip.h {
            return;
        }
        if for_host(&slip.acts[at].act) {
            let act = slip.acts.remove(at).act;
            let empty = slip.acts.is_empty() && slip.is_empty();
            self.acts.remove(&id);
            if empty {
                self.slips.remove(&about);
            }
            self.keep_slip(about, true);
            let let_done = self.let_done(h, id, &outcome);
            let cleared = !let_done && self.cleared(h, id, &outcome);
            if !let_done && !cleared {
                if let Outcome::No(no) = &outcome {
                    self.say_note(&no.words);
                } else if matches!(act, Act::Clear)
                    && let Some(road) = self.hosts[h].road.clone()
                {
                    self.ask_takes(&road, true);
                }
            }
            if matches!(act, Act::Account(_)) && matches!(outcome, Outcome::No(_)) {
                self.ask(h, crate::Asked::Agents, nova_model::Get::Agents);
            }
            return;
        }
        let thing = ThingId(about);
        let item = item_of(&slip.acts[at].act);
        let held = self.chats.iter().find(|c| c.thing == thing).zip(item).and_then(|(c, i)| c.item(i));
        let makes = matches!(slip.acts[at].act, Act::Make { .. } | Act::MakeWorkspace { .. });
        let lets = matches!(slip.acts[at].act, Act::RightsHere { .. });
        // Later rights can supersede a chat choice, but cannot approve a team and its measurement command.
        let strict = lets
            && matches!(&outcome, Outcome::No(no) if no.code != NoCode::Late
            || slip.acts[at..].iter().any(|s| !s.said && matches!(s.act, Act::Swarm { .. })));
        let no = match outcome {
            Outcome::Ok => None,
            // The host has it already, by an act that was forgotten there or here. Nobody else makes these ids.
            Outcome::No(no) if no.code == NoCode::Clash && (held.is_some() || makes) => None,
            Outcome::No(no) => Some(no.words),
        };
        let team = no.is_none() && matches!(slip.acts[at].act, Act::Swarm { .. });
        let left = no.is_none() && matches!(slip.acts[at].act, Act::Room(nova_model::rooms::DoRoom::Leave { .. }));
        let adding = matches!(slip.acts[at].act, Act::AddSkill { .. });
        let added = adding && no.is_none();
        let mut back = None;
        if let Some(why) = no.as_ref().filter(|_| strict) {
            // They were meant for an agent that may less or more than it would now.
            let mut team = None;
            for s in slip.acts[at..].iter_mut().filter(|s| !s.said) {
                match &s.act {
                    Act::Swarm { goal, .. } => team = goal.picks.first(),
                    Act::Say { .. } => {}
                    _ => continue,
                }
                s.no = Some(why.clone());
            }
            if let Some(pick) = team {
                slip.pick.get_or_insert_with(|| pick.clone());
            }
        }
        if let Act::RightsHere { rights, .. } = slip.acts[at].act
            && !slip.acts[at + 1..].iter().any(|s| matches!(s.act, Act::RightsHere { .. }))
            && let Some(start) = slip.acts.iter_mut().find(|s| s.no.is_some() && matches!(s.act, Act::Swarm { .. }))
        {
            if let Some(why) = &no {
                start.no = Some(why.clone());
                slip.rights = rights;
                slip.reset_rights = rights.is_none();
            } else {
                slip.rights = None;
                slip.reset_rights = false;
            }
        }
        match (no, &slip.acts[at].act) {
            (Some(why), Act::Swarm { goal, .. }) => {
                if slip.can_restore_pick(at) {
                    slip.pick = goal.picks.first().cloned();
                    slip.picked = false;
                }
                slip.acts[at].no = Some(why);
                self.keep_slip(about, true);
            }
            (Some(why), Act::Say { pick, .. }) => {
                if slip.can_restore_pick(at) {
                    slip.pick.clone_from(pick);
                    slip.picked = false;
                }
                slip.acts[at].no = Some(why);
            }
            // Nothing that the person did: it has a later word, or is too old to know this.
            (Some(_), Act::Know(_)) => {
                slip.acts.remove(at);
                self.acts.remove(&id);
            }
            (Some(why), act) => {
                if let Act::Stop { thing } = act {
                    self.stopped.remove(thing);
                }
                let answered = if let Act::Answer { ask, .. } = act { Some(*ask) } else { None };
                if let Act::SendAgainWith { pick, .. } = act
                    && slip.can_restore_pick(at)
                {
                    slip.pick = Some(pick.clone());
                    slip.picked = true;
                }
                let lost = plans::words_in(&slip.acts.remove(at).act);
                self.acts.remove(&id);
                match answered {
                    Some(ask) => self.answer_refused(thing, ask, &why),
                    None => self.say_note(&why),
                }
                if let Some((home, words)) = lost {
                    self.slip(home).give_back(&words, &[]);
                    self.keep_slip(home.0, true);
                    self.show(Show::Box(home));
                    self.say_note(words::BACK_IN_THE_BOX);
                }
            }
            (None, act) => {
                if let Act::Swarm { goal, .. } = act
                    && !self.rows.get(&about).is_some_and(|r| Self::measured(&r.row))
                {
                    slip.team_setup = Some((goal.clone(), slip.acts[at].at));
                }
                if let Act::Stop { thing } = act
                    && let Some(stopped) = self.stopped.get_mut(thing)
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
                            Some((said.text.clone(), said.files.clone()))
                        }
                        None => slip.acts[at].back.take(),
                        _ => None,
                    };
                }
                slip.acts[at].done = true;
                self.acts.remove(&id);
                self.answered.insert(about);
            }
        }
        if let Some((said, files)) = back {
            self.back_to(thing, &said, &files);
            self.keep_slip(about, true);
        }
        if added {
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
        if lets || team {
            self.keep_slip(about, true);
        }
        if lets {
            self.hand_over(h);
        }
    }

    /// Lets go of what was done. The answer to something asked twice comes before the list and the thread that have it
    /// in them, so until those are there it goes on showing.
    pub(crate) fn settle_acts(&mut self) {
        for about in std::mem::take(&mut self.answered) {
            let Some(slip) = self.slips.get_mut(&about) else { continue };
            if !self.hosts[slip.h].listed() || self.chats.iter().any(|c| c.thing.0 == about && c.coming()) {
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
                row = apply(&sending.act, row, sending.at);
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
            let Act::Say { item, text, files, pick, how, .. } = &s.act else { return None };
            let state = match &s.no {
                Some(why) => State::Refused(why.clone()),
                None if s.said && host.reach == Reach::Away && host.road.as_deref() != Some(HERE) => {
                    State::Lost(host.called().into())
                }
                None if s.said || host.reach == Reach::Here => State::Going,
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
            };
            let stands = how.is_next().then_some(0);
            let item = Item { id: *item, thing, n: 0, rev: 0, at: s.at, run: None, stands, body: Body::Said(said) };
            Some(Typed { item, state })
        });
        chat.typed(typed.collect());
        // An answer that is on its way says so where it was asked.
        let answers =
            slip.waits().filter_map(|s| if let Act::Answer { ask, .. } = &s.act { Some(ItemId(ask.0)) } else { None });
        answers.for_each(|it| chat.touch(it));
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
                (*ask == q.id).then(|| crate::row::chose(answer, q.choices, q.always))
            } else {
                None
            }
        };
        q.yours = slip.waits().find_map(mine);
        let host = &self.hosts[slip.h];
        q.note = q.yours.as_ref().filter(|_| host.reach != Reach::Here).map(|_| crate::words::waits_for(host.called()));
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
