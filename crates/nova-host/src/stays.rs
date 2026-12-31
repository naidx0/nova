//! Whether a session may be put away by itself. Closing what somebody still needs is worse than leaving a hundred open, so
//! this only looks for a reason to stay, and what nobody can tell is one.
//!
//! A session, all that work for it, and the pages and terminals beside them are one piece: one part stays, all stay.

use crate::{
    Core, Host, copies::is_due, foreign, goals, jobs, opened::Needed, plans, rooms, routines, terminal::Shell, uses,
};
use nova_agents::runs;
use nova_model::{Kind, Mark, PlanId, Rev, Thing, ThingId, plans::Step, tools};
use nova_store::{Finder, Result, Write};
use std::collections::{HashMap, HashSet};

/// Why a session stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stays {
    /// Its agent or one that helps is at it, or something is still on its way.
    Works,
    /// Only the person can go on, or it has a card for them.
    Asks,
    /// For a command that it left running, for a helper, or another one waits for it.
    Waits,
    /// For a time, or for its plan to open again.
    Later,
    /// A goal or a plan goes on with it.
    Goal,
    Unread,
    /// It did not get to its end, and nobody has seen that, or has decided what now.
    Failed,
    /// Words of the person that nobody has read.
    Words,
    /// A program runs for it or in one of its terminals.
    Runs,
    /// A page of it is open in a window, and nobody said that nothing would be lost.
    Page,
    /// The person has it in front of them, or a part of it.
    Seen,
    /// An agent has a page or a window in hand.
    Hand,
    /// What was changed in a copy is not in the project.
    Changes,
    Shared,
    Routine,
    Pinned,
    /// Another open session, a plan, a routine or a pinned page leads there.
    Linked,
    /// It is Nova's own talk, a part of another one, or no session that this version knows.
    Other,
    /// Nobody could tell.
    Unsure,
}

/// What runs on this computer, looked at once for all sessions. That takes a while, so never while the engine is held.
#[derive(Debug, Default)]
pub struct Programs {
    sessions: HashSet<ThingId>,
    terminals: HashSet<ThingId>,
}

impl Programs {
    /// Nothing: the system did not say what runs.
    pub fn of(look: &runs::Look, shells: &[Shell]) -> Option<Self> {
        if !look.sees(std::process::id()) {
            return None;
        }
        let sessions = runs::all_in(look).into_iter().map(|it| ThingId(it.session)).collect();
        // A shell that is not in the look may have begun after it.
        let runs = |it: &&Shell| {
            !it.plain || !look.sees(it.program.0) || runs::within(look, it.thing.0, it.program, false).is_some()
        };
        Some(Self { sessions, terminals: shells.iter().filter(runs).map(|it| it.thing).collect() })
    }
}

/// Which session leads where, by the letters of the ids. To read all talks takes a while, so never while the engine is held.
#[derive(Clone, Debug, Default)]
pub struct Links(HashMap<ThingId, (Rev, Vec<String>)>);

impl Links {
    /// Of the open sessions of the person, and of their pinned pages. One in which nothing happened since is not read again.
    /// Nova's own talk names whatever it began, and leads to nothing that somebody has to keep.
    pub fn of(self, finder: &Finder, nova: ThingId, open: &[Thing]) -> Result<Self> {
        let (mut old, mut new) = (self.0, HashMap::new());
        for it in open.iter().filter(|it| it.id != nova) {
            let ends = match old.remove(&it.id).filter(|known| known.0 == it.rev) {
                Some(known) => known.1,
                None => finder.links_in(it.id)?,
            };
            new.insert(it.id, (it.rev, ends));
        }
        for it in finder.things()?.0.iter().filter(|it| it.pinned && !it.settled) {
            if let Kind::Page { url, .. } = &it.kind {
                new.insert(it.id, (it.rev, tools::links_in(url).collect()));
            }
        }
        Ok(Self(new))
    }
}

/// What the store does not know.
pub struct Around<'a> {
    pub nova: ThingId,
    pub needed: &'a Needed,
    /// Nothing: nobody could look.
    pub programs: Option<&'a Programs>,
    /// Nothing: nobody could look.
    pub links: Option<&'a Links>,
    /// The talks that a window has open: in front, or because they ask something.
    pub open: HashSet<ThingId>,
    /// The pages that are alive in a window, without those of which it says that nothing would be lost there.
    pub pages: HashSet<ThingId>,
    /// The sessions that have a window of another program, or that a command for a terminal is on its way to.
    pub lent: HashSet<ThingId>,
}

/// A session with all that goes with it.
pub struct Piece {
    /// The session first, then those that work for it.
    talks: Vec<Thing>,
    /// What was opened for them and what the person put beside them.
    tools: Vec<Thing>,
}

impl Piece {
    pub fn of(w: &Write, id: ThingId) -> Result<Self> {
        let (mut talks, mut tools) = (vec![], vec![]);
        for id in jobs::with_helpers(w, id)? {
            talks.extend(w.thing(id)?);
            tools.extend(w.belong_to(id)?.into_iter().filter(|it| !it.is_thread() && it.with.or(it.from) == Some(id)));
        }
        Ok(Self { talks, tools })
    }

    pub fn all(&self) -> impl Iterator<Item = &Thing> {
        self.talks.iter().chain(&self.tools)
    }

    fn has(&self, ids: &HashSet<ThingId>) -> bool {
        self.all().any(|it| ids.contains(&it.id))
    }
}

/// Why this session stays, or nothing: it may go. Asked in the write that puts it away, so nothing comes in between.
pub fn stays(w: &Write, around: &Around, id: ThingId) -> Option<Stays> {
    looks(w, around, id).unwrap_or(Some(Stays::Unsure))
}

fn looks(w: &Write, around: &Around, id: ThingId) -> Result<Option<Stays>> {
    let Some(own) = w.thing(id)? else { return Ok(Some(Stays::Other)) };
    // A helper goes with its session, also when that is on another computer. One that Nova started for the person is one of
    // theirs, and so is one that they began from a page.
    let helps = own.from.filter(|from| *from != around.nova).map(|from| w.thing(from)).transpose()?.flatten();
    let helps = helps.filter(Thing::is_thread);
    if id == around.nova
        || own.settled
        || own.inside
        || !own.is_thread()
        || helps.is_some()
        || crate::tools::afar::is_owned(w, id)?
    {
        return Ok(Some(Stays::Other));
    }
    let piece = Piece::of(w, id)?;
    if piece.tools.iter().any(|it| !matches!(it.kind, Kind::Page { .. } | Kind::Terminal { .. })) {
        return Ok(Some(Stays::Unsure));
    }
    for (is, why) in ROWS {
        if is(w, around, &piece)? {
            return Ok(Some(*why));
        }
    }
    Ok(None)
}

type Is = fn(&Write, &Around, &Piece) -> Result<bool>;

/// One line for each reason, and one test for each line.
const ROWS: &[(Is, Stays)] = &[
    (works, Stays::Works),
    (asks, Stays::Asks),
    (waits, Stays::Waits),
    (later, Stays::Later),
    (goal, Stays::Goal),
    (unread, Stays::Unread),
    (failed, Stays::Failed),
    (words, Stays::Words),
    (program, Stays::Runs),
    (hand, Stays::Hand),
    (seen, Stays::Seen),
    (page, Stays::Page),
    (changes, Stays::Changes),
    (shared, Stays::Shared),
    (routine, Stays::Routine),
    (pinned, Stays::Pinned),
    (linked, Stays::Linked),
];

/// `piece.talks.iter().any`, for a question that can fail.
fn any(talks: &[Thing], is: impl Fn(&Thing) -> Result<bool>) -> Result<bool> {
    talks.iter().map(is).find(|it| !matches!(it, Ok(false))).unwrap_or(Ok(false))
}

fn works(w: &Write, _: &Around, piece: &Piece) -> Result<bool> {
    // A turn, a message on its way, a call that is not over, and what an agent left running.
    let busy = w.busy()?;
    Ok(piece.all().any(|it| matches!(it.mark, Mark::Working { .. }) || busy.contains(&it.id)))
}

fn asks(w: &Write, _: &Around, piece: &Piece) -> Result<bool> {
    let cards = w.open_decisions()?;
    if piece.all().any(|it| it.mark == Mark::Asks || cards.iter().any(|card| card.is_about(it.id))) {
        return Ok(true);
    }
    any(&piece.talks, |it| {
        let plan = w.plan(PlanId::of(it.id))?.filter(|plan| !plan.gone);
        Ok(plan.is_some_and(|plan| plan.steps.iter().any(|step| !step.wishes.is_empty())))
    })
}

fn waits(w: &Write, _: &Around, piece: &Piece) -> Result<bool> {
    let errands = w.errands()?;
    let told = |it: &Thing| errands.iter().any(|one| one.thing == Some(it.id) && !one.state.over());
    if piece.all().any(|it| it.waits() || it.background.is_some() || told(it)) {
        return Ok(true);
    }
    any(&piece.talks, |it| {
        Ok(!w.waits_of(it.id)?.is_empty() || !w.waits_upon(it.id)?.is_empty() || w.at_work_for(it.id)? > 0)
    })
}

fn later(w: &Write, _: &Around, piece: &Piece) -> Result<bool> {
    let limit = |it: &Thing| it.limit.is_some_and(|it| it.until.is_none_or(|until| until > w.now));
    Ok(piece.talks.iter().any(|it| it.again.is_some() || limit(it)))
}

fn goal(w: &Write, _: &Around, piece: &Piece) -> Result<bool> {
    any(&piece.talks, |it| Ok(goals::is_on(it) || plans::is_on(w, it.id)?))
}

fn unread(w: &Write, _: &Around, piece: &Piece) -> Result<bool> {
    // What a helper came to is in the answer of its session. Of one that the person wrote to they want to hear themselves.
    let wrote = |it: &Thing| -> Result<bool> { Ok(it.spoke.is_some() || !foreign::mine(w, it.id)?.is_empty()) };
    let own = piece.talks.first().map(|it| it.id);
    any(&piece.talks, |it| Ok(it.mark == Mark::Fresh && (Some(it.id) == own || wrote(it)?)))
}

fn failed(w: &Write, _: &Around, piece: &Piece) -> Result<bool> {
    let Some((own, helpers)) = piece.talks.split_first() else { return Ok(true) };
    // The person saw that it ended so, and left it. Of a helper they have to say what becomes of its task.
    let unseen = own.mark == Mark::Stopped && !uses::looked_at(w, own)?;
    Ok(unseen || helpers.iter().any(Thing::undecided))
}

fn words(w: &Write, _: &Around, piece: &Piece) -> Result<bool> {
    let only_there = uses::only_there(w)?;
    if piece.has(&only_there) {
        return Ok(true);
    }
    any(&piece.talks, |it| Ok(!it.waiting.is_empty() || w.drafts(it.id)?.iter().any(|it| !it.text.trim().is_empty())))
}

fn program(_: &Write, around: &Around, piece: &Piece) -> Result<bool> {
    Ok(around.programs.is_none_or(|it| piece.has(&it.sessions) || piece.has(&it.terminals)))
}

fn hand(_: &Write, around: &Around, piece: &Piece) -> Result<bool> {
    let page = |it: &Thing| matches!(it.kind, Kind::Page { .. }) && around.needed.runs.contains(&it.id);
    Ok(piece.has(&around.lent) || piece.tools.iter().any(page))
}

fn seen(_: &Write, around: &Around, piece: &Piece) -> Result<bool> {
    Ok(piece.has(&around.open) || piece.has(&around.needed.person))
}

fn page(_: &Write, around: &Around, piece: &Piece) -> Result<bool> {
    Ok(piece.has(&around.pages))
}

fn changes(_: &Write, _: &Around, piece: &Piece) -> Result<bool> {
    // Nobody has looked yet at what the last turn changed: then it may be something.
    let holds = |it: &Thing| {
        it.copy.as_ref().is_some_and(|copy| copy.waits() || copy.moves() || copy.there() && is_due(it, copy))
    };
    Ok(piece.talks.iter().any(holds))
}

fn shared(w: &Write, _: &Around, piece: &Piece) -> Result<bool> {
    let ids: HashSet<_> = piece.all().map(|it| it.id).collect();
    rooms::has_any(w, &ids)
}

fn routine(w: &Write, _: &Around, piece: &Piece) -> Result<bool> {
    let runs: Vec<_> = w.routines()?.iter().filter_map(routines::runs).collect();
    Ok(piece.talks.iter().any(|it| runs.contains(&it.id)))
}

fn pinned(_: &Write, _: &Around, piece: &Piece) -> Result<bool> {
    Ok(piece.all().any(|it| it.pinned))
}

fn linked(w: &Write, around: &Around, piece: &Piece) -> Result<bool> {
    let leads = |end: &String| piece.all().any(|it| tools::is(it.id.0, end));
    let says = |text: &str| tools::links_in(text).any(|end| leads(&end));
    let Some(links) = around.links else { return Ok(true) };
    let other = |id: ThingId| piece.all().all(|it| it.id != id);
    for (from, (_, ends)) in links.0.iter().filter(|it| other(*it.0)) {
        if ends.iter().any(leads) && w.thing(*from)?.is_some_and(|it| !it.settled) {
            return Ok(true);
        }
    }
    let step = |it: &Step| says(&it.words) || says(&it.done_when);
    for plan in w.plans()?.iter().filter(|it| !it.gone && other(it.thing)) {
        if (says(&plan.why) || plan.steps.iter().any(step)) && w.thing(plan.thing)?.is_some_and(|it| !it.settled) {
            return Ok(true);
        }
    }
    Ok(w.routines()?.iter().any(|it| says(&it.what)))
}

impl Core {
    /// What the engine and its windows know now, beside the store.
    pub fn around<'a>(
        &self,
        host: &Host,
        needed: &'a Needed,
        programs: Option<&'a Programs>,
        links: Option<&'a Links>,
    ) -> Around<'a> {
        let windows = || self.windows.values();
        Around {
            nova: host.nova,
            needed,
            programs,
            links,
            open: windows().flat_map(|it| it.open.iter().copied()).collect(),
            pages: windows().flat_map(|it| it.pages.iter().filter(|page| !it.rests.contains(page)).copied()).collect(),
            lent: host.lends.whose().into_iter().chain(host.terminals.waited_for()).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rooms::Grant;
    use nova_model::{
        AtLimit, Background, Body, Copied, Copying, Decided, Decision, DecisionId, Draft, DraftId, Errand, ErrandId,
        Goal, ItemId, Mark, Ms, PersonId, Pick, Profile, Routine, RoutineId, RunId, STOPPED, Said, Sent, Stage, Stands,
        StepId, Uses, Who, Work, WorkspaceId,
        plans::{Plan, State, Step, What, Wish},
        rooms::{Guest, May, Person, Room, See, Shared, SharedIs},
        routines::{Came, Run, When},
        waiting::Waiting,
    };
    use nova_store::{Keep, Store, Turn, Wait};
    use uuid::Uuid;

    const WORKS: Mark = Mark::Working { work: Work::Run };

    #[derive(Clone, Copy)]
    struct Ids {
        nova: ThingId,
        own: ThingId,
        helper: ThingId,
        page: ThingId,
        terminal: ThingId,
    }

    /// A session at rest that was read, with a helper that is done, and a page and a terminal beside it.
    struct World {
        store: Store,
        at: Ids,
        needed: Needed,
        programs: Option<Programs>,
        links: Option<Links>,
        open: HashSet<ThingId>,
        pages: HashSet<ThingId>,
        lent: HashSet<ThingId>,
        _folder: tempfile::TempDir,
    }

    fn thread() -> Kind {
        Kind::Thread { pick: None }
    }

    impl World {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let store = Store::open(&folder.path().join("nova.db")).unwrap();
            let [nova, own, helper, page, terminal] = std::array::from_fn(|_| ThingId::new());
            let mut it = Self {
                store,
                at: Ids { nova, own, helper, page, terminal },
                needed: Needed::default(),
                programs: Some(Programs::default()),
                links: Some(Links::default()),
                open: HashSet::new(),
                pages: HashSet::new(),
                lent: HashSet::new(),
                _folder: folder,
            };
            it.puts(nova, thread(), None, Mark::Seen);
            it.puts(own, thread(), None, Mark::Seen);
            it.puts(helper, thread(), Some(own), Mark::Fresh);
            let site = Kind::Page { url: "https://shop.example".into(), profile: Profile::Agents };
            it.puts(page, site, Some(own), Mark::Idle);
            it.puts(terminal, Kind::Terminal { shell: None }, Some(helper), Mark::Idle);
            it
        }

        fn puts(&mut self, id: ThingId, kind: Kind, from: Option<ThingId>, mark: Mark) {
            let new = Thing::new(id, WorkspaceId::new(), kind, "One".into(), 0);
            self.write(|w| w.put_thing(Thing { from, mark, ..new }));
        }

        fn write<T>(&mut self, does: impl FnOnce(&mut Write) -> Result<T>) -> T {
            self.store.write(Keep::Soon, does).unwrap().0
        }

        fn is(&mut self, id: ThingId, change: impl FnOnce(&mut Thing)) {
            self.write(|w| w.change_thing(id, change));
        }

        fn stays(&mut self) -> Option<Stays> {
            self.why(self.at.own)
        }

        fn why(&mut self, id: ThingId) -> Option<Stays> {
            let around = Around {
                nova: self.at.nova,
                needed: &self.needed,
                programs: self.programs.as_ref(),
                links: self.links.as_ref(),
                open: self.open.clone(),
                pages: self.pages.clone(),
                lent: self.lent.clone(),
            };
            self.store.write(Keep::Soon, |w| Ok(stays(w, &around, id))).unwrap().0
        }
    }

    /// Whether this is what holds it: before it the session may go.
    fn holds(why: Stays, does: impl FnOnce(&mut World, Ids)) {
        let mut w = World::new();
        assert_eq!(w.stays(), None, "nothing holds it yet");
        let at = w.at;
        does(&mut w, at);
        assert_eq!(w.stays(), Some(why));
    }

    fn message(sent: Sent) -> Body {
        let (by, text, files) = (Who::Me, "And the prices?".into(), vec![]);
        Body::Said(Said { by, text, files, pick: None, sent, answers: vec![], left_out: false, chosen: vec![] })
    }

    fn hour(w: &Write) -> Ms {
        w.now + 3_600_000
    }

    #[test]
    fn a_session_at_rest_may_go_with_all_that_belongs_to_it() {
        let mut w = World::new();
        let at = w.at;
        assert_eq!(w.stays(), None);
        // A group is only an order of the list, and comes back with it.
        w.is(at.own, |it| it.group = Some("Shop".into()));
        assert_eq!(w.stays(), None);
    }

    #[test]
    fn who_works_stays() {
        holds(Stays::Works, |w, at| w.is(at.own, |it| it.mark = WORKS));
        holds(Stays::Works, |w, at| w.is(at.helper, |it| it.mark = WORKS));
        // A command in a terminal, or a page that an agent goes through.
        holds(Stays::Works, |w, at| w.is(at.terminal, |it| it.mark = WORKS));
    }

    #[test]
    fn what_is_still_on_its_way_holds_it() {
        let turn = Turn { run: RunId::new(), agent: "claude".into(), at: 0 };
        holds(Stays::Works, |w, at| w.write(|s| s.set_turn(at.helper, Some(&turn))));
        holds(Stays::Works, |w, at| w.write(|s| s.add(at.own, ItemId::new(), None, message(Sent::Waiting)).map(drop)));
        holds(Stays::Works, |w, at| w.write(|s| s.set_left(at.own, true)));
    }

    #[test]
    fn who_asks_stays() {
        holds(Stays::Asks, |w, at| w.is(at.own, |it| it.mark = Mark::Asks));
        holds(Stays::Asks, |w, at| w.is(at.helper, |it| it.mark = Mark::Asks));
        // The person sees to it in an hour.
        holds(Stays::Asks, |w, at| {
            let until = w.write(|s| Ok(hour(s)));
            w.is(at.own, |it| (it.mark, it.times.later) = (Mark::Asks, Some(until)));
        });
    }

    #[test]
    fn an_open_card_about_it_holds_it_also_when_it_was_put_off() {
        let card = |about, also: Vec<ThingId>, later: Option<Ms>, state| {
            let new = Decision::new(DecisionId::new(), "agent", "Which one?", "", 0);
            Decision { about, also, later, state, ..new }
        };
        holds(Stays::Asks, |w, at| {
            w.write(|s| s.put_decision(card(Some((at.own, None)), vec![], None, Decided::Open)))
        });
        holds(Stays::Asks, |w, at| w.write(|s| s.put_decision(card(None, vec![at.helper], None, Decided::Open))));
        holds(Stays::Asks, |w, at| {
            w.write(|s| s.put_decision(card(Some((at.page, None)), vec![], Some(hour(s)), Decided::Open)));
        });
    }

    #[test]
    fn a_step_that_was_proposed_holds_it() {
        holds(Stays::Asks, |w, at| {
            let mut plan = Plan::new(at.own, 0);
            let mut step = Step::new(StepId::new(), "Write the page");
            step.wishes = vec![Wish { from: Some(at.helper), what: What::New }];
            plan.steps = vec![step];
            w.write(|s| s.put_plan(plan));
        });
    }

    #[test]
    fn who_waits_for_a_command_or_a_test_stays() {
        let tests = |serves| Some(Background { count: 1, names: vec!["cargo test".into()], serves });
        holds(Stays::Waits, |w, at| w.is(at.own, |it| it.background = tests(false)));
        holds(Stays::Waits, |w, at| w.is(at.helper, |it| it.background = tests(false)));
        // Its program is gone, and the command still wakes it.
        holds(Stays::Waits, |w, at| w.is(at.helper, |it| it.commands = vec!["cargo test".into()]));
        // A server of it would end.
        holds(Stays::Waits, |w, at| w.is(at.own, |it| it.background = tests(true)));
    }

    #[test]
    fn who_waits_for_a_helper_and_whom_another_waits_for_stay() {
        let wait = |thing, upon| Wait { id: ItemId::new(), thing, upon: Some(upon), held: false, answer: None };
        holds(Stays::Waits, |w, at| w.write(|s| s.put_wait(&wait(at.own, at.helper))));
        holds(Stays::Waits, |w, at| w.write(|s| s.put_wait(&wait(at.own, ThingId::new()))));
        holds(Stays::Waits, |w, at| w.write(|s| s.put_wait(&wait(ThingId::new(), at.own))));
        // Somebody works for it who stands elsewhere.
        holds(Stays::Waits, |w, at| {
            let far = ThingId::new();
            w.puts(far, thread(), None, WORKS);
            w.write(|s| s.set_chain(far, nova_store::Chain { by: Some(at.own), depth: 1, hops: 0 }));
        });
    }

    #[test]
    fn what_nova_does_there_for_the_person_holds_it() {
        holds(Stays::Waits, |w, at| {
            let (what, thing) = ("Bring December back".into(), Some(at.own));
            let it = Errand { id: ErrandId::new(), rev: 0, what, thing, state: Stands::AtIt, made: 0, touched: 0 };
            w.write(|s| s.put_errand(it));
        });
    }

    #[test]
    fn who_waits_for_a_time_stays_until_then() {
        holds(Stays::Later, |w, at| w.is(at.own, |it| it.again = Some(1)));
        holds(Stays::Later, |w, at| {
            let until = w.write(|s| Ok(hour(s)));
            w.is(at.helper, |it| (it.mark, it.limit) = (Mark::Stopped, Some(AtLimit { until: Some(until) })));
        });
        // Nobody said when.
        holds(Stays::Later, |w, at| {
            w.is(at.own, |it| (it.mark, it.limit) = (Mark::Stopped, Some(AtLimit { until: None })))
        });
    }

    #[test]
    fn a_goal_holds_it_until_it_is_over() {
        let goal = |is| Some(Goal { is, ..Goal::new("All tests are green".into()) });
        for is in [Stage::Wished, Stage::Works, Stage::Asks(nova_model::AskId(Uuid::now_v7()))] {
            holds(Stays::Goal, |w, at| w.is(at.own, |it| it.goal = goal(is)));
        }
        let mut w = World::new();
        let at = w.at;
        w.is(at.own, |it| it.goal = goal(Stage::Done));
        assert_eq!(w.stays(), None);
    }

    #[test]
    fn a_plan_at_work_holds_it() {
        for state in [State::Works, State::Waits] {
            holds(Stays::Goal, |w, at| {
                let mut plan = Plan::new(at.own, 0);
                plan.steps = vec![Step { state: state.clone(), ..Step::new(StepId::new(), "Write the page") }];
                w.write(|s| s.put_plan(plan));
            });
        }
    }

    #[test]
    fn unread_stays_and_of_helpers_only_whom_the_person_wrote_to() {
        holds(Stays::Unread, |w, at| w.is(at.own, |it| it.mark = Mark::Fresh));
        holds(Stays::Unread, |w, at| w.is(at.helper, |it| it.spoke = Some(1)));
        // Before 0.0.9 nothing in its row said that somebody wrote there.
        holds(Stays::Unread, |w, at| {
            w.write(|s| s.add(at.helper, ItemId::new(), None, message(Sent::Taken)).map(drop))
        });
    }

    #[test]
    fn who_failed_stays_until_somebody_decides() {
        holds(Stays::Failed, |w, at| w.is(at.own, |it| it.fails("It broke".into())));
        holds(Stays::Failed, |w, at| w.is(at.helper, |it| it.fails("It broke".into())));
        holds(Stays::Failed, |w, at| w.is(at.helper, |it| (it.mark, it.line) = (Mark::Seen, STOPPED.into())));
        // The person goes on without it.
        let mut w = World::new();
        let at = w.at;
        w.is(at.helper, |it| it.fails("It broke".into()));
        w.is(at.helper, |it| it.pressed(true, 1));
        assert_eq!(w.stays(), None);
    }

    /// Else one that failed would stay for good.
    #[test]
    fn who_failed_or_was_stopped_may_go_once_the_person_has_looked_at_it() {
        type Change = fn(&mut Thing);
        let ends: [Change; 2] = [|it| it.fails("It broke".into()), |it| it.mark = Mark::Stopped];
        for end in ends {
            let mut w = World::new();
            let at = w.at;
            let looks = |w: &mut World, ago| {
                let it = Uses { window: Uuid::now_v7(), things: vec![(at.own, ago)], only_here: vec![] };
                w.write(|s| uses::note(s, at.nova, &it, false));
            };
            let then = w.write(|s| Ok(s.now - 3_600_000));
            w.is(at.own, end);
            w.is(at.own, |it| it.touched = then);
            assert_eq!(w.stays(), Some(Stays::Failed));
            looks(&mut w, 2 * 3_600_000);
            assert_eq!(w.stays(), Some(Stays::Failed), "that was before it ended");
            looks(&mut w, 0);
            assert_eq!(w.stays(), None);
            // It fails once more, and nobody was there.
            w.is(at.own, |it| it.touched = then + 2 * 3_600_000);
            assert_eq!(w.stays(), Some(Stays::Failed));
        }
    }

    #[test]
    fn words_that_were_not_sent_hold_it() {
        let draft = |thing, text: &str| Draft {
            id: DraftId::of(thing, Uuid::now_v7()),
            rev: 0,
            thing,
            on: "Phone".into(),
            text: text.into(),
            at: 0,
        };
        holds(Stays::Words, |w, at| w.write(|s| s.put_draft(draft(at.own, "And one more"))));
        holds(Stays::Words, |w, at| w.write(|s| s.put_draft(draft(at.helper, "And one more"))));
        // A long text or a picture that is only on the phone, which is off.
        holds(Stays::Words, |w, at| {
            let it = Uses { window: Uuid::now_v7(), things: vec![], only_here: vec![at.own] };
            w.write(|s| uses::note(s, at.nova, &it, false));
        });
        holds(Stays::Words, |w, at| {
            w.is(at.own, |it| it.waiting = Waiting { order: vec![ItemId::new()], ..Waiting::default() })
        });
    }

    #[test]
    fn a_program_that_runs_holds_it_and_so_does_not_knowing() {
        holds(Stays::Runs, |w, at| w.programs.as_mut().unwrap().sessions = [at.own].into());
        holds(Stays::Runs, |w, at| w.programs.as_mut().unwrap().sessions = [at.helper].into());
        holds(Stays::Runs, |w, at| w.programs.as_mut().unwrap().terminals = [at.terminal].into());
        // Its tab was closed, and it runs on.
        holds(Stays::Runs, |w, at| {
            w.is(at.terminal, |it| it.settle(true));
            w.programs.as_mut().unwrap().terminals = [at.terminal].into();
        });
        // One that the person put beside it.
        holds(Stays::Runs, |w, at| {
            let theirs = ThingId::new();
            w.puts(theirs, Kind::Terminal { shell: None }, None, Mark::Idle);
            w.is(theirs, |it| it.with = Some(at.own));
            w.programs.as_mut().unwrap().terminals = [theirs].into();
        });
        holds(Stays::Runs, |w, _| w.programs = None);
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "the next one starts it"]
    fn waits_for_a_line() {
        _ = std::io::stdin().read_line(&mut String::new());
    }

    /// The real look, at real programs.
    #[cfg(unix)]
    #[test]
    fn the_look_at_programs_finds_what_runs_in_a_shell_and_for_a_session() {
        use std::{
            os::unix::process::CommandExt,
            process::{Child, Command, Stdio},
            time::{Duration, Instant},
        };
        struct Ends(Child);
        impl Drop for Ends {
            fn drop(&mut self) {
                // Nobody reads what is left of it, and its own child ends with the pipe.
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let shell = |script: &str| {
            let mut bash = Command::new("bash");
            bash.args(["-c", script]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
            Ends(bash.process_group(0).spawn().unwrap())
        };
        // One waits for the next command, in the other one a command waits for its words, in a group of its own.
        let (rests, runs) = (shell("read line"), shell("set -m; cat <&0 & wait"));
        let [idle, at_work, unknown] = std::array::from_fn(|_| ThingId::new());
        let of = |thing, id| Shell { thing, program: (id, runs::born(id).unwrap_or(0)), plain: true };
        let session = ThingId::new();
        // One that somebody built, as an agent or a server is: of the programs of a Mac itself, `sleep` among them, the system
        // does not say what is around them.
        let mut marked = Command::new(std::env::current_exe().unwrap());
        marked
            .args(["--ignored", "--exact", "stays::tests::waits_for_a_line"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null());
        let _marked = Ends(marked.env(runs::SESSION, session.to_string()).process_group(0).spawn().unwrap());
        let shells = [
            of(idle, rests.0.id()),
            of(at_work, runs.0.id()),
            Shell { thing: unknown, program: (u32::MAX, 1), plain: true },
        ];
        let begins = Instant::now();
        let found = loop {
            let found = Programs::of(&runs::Look::now(), &shells).expect("a look");
            let all = found.terminals.contains(&at_work) && found.sessions.contains(&session);
            if all || begins.elapsed() > Duration::from_secs(10) {
                break found;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(found.terminals, [at_work, unknown].into(), "{shells:?}", shells = [idle, at_work, unknown]);
        assert!(found.sessions.contains(&session));
        // One command and no shell to type in runs as long as it is there.
        let whole = Shell { plain: false, ..of(idle, rests.0.id()) };
        assert_eq!(Programs::of(&runs::Look::now(), &[whole]).unwrap().terminals, [idle].into());
    }

    #[test]
    fn what_an_agent_has_in_hand_holds_it() {
        holds(Stays::Hand, |w, at| _ = w.needed.runs.insert(at.page));
        holds(Stays::Hand, |w, at| _ = w.lent.insert(at.own));
        // A shell at rest is there, and runs nothing.
        let mut w = World::new();
        let at = w.at;
        w.needed.runs.insert(at.terminal);
        assert_eq!(w.stays(), None);
    }

    #[test]
    fn what_the_person_has_before_them_or_took_over_holds_it() {
        holds(Stays::Seen, |w, at| _ = w.open.insert(at.own));
        holds(Stays::Seen, |w, at| _ = w.open.insert(at.helper));
        holds(Stays::Seen, |w, at| _ = w.needed.person.insert(at.page));
        holds(Stays::Seen, |w, at| _ = w.needed.person.insert(at.terminal));
    }

    #[test]
    fn a_page_that_is_open_in_a_window_holds_it() {
        holds(Stays::Page, |w, at| _ = w.pages.insert(at.page));
    }

    #[test]
    fn changes_that_are_not_in_the_project_hold_it() {
        let copy = |is, changed| Some(Box::new(Copied { is, changed, ..Copied::default() }));
        holds(Stays::Changes, |w, at| w.is(at.helper, |it| it.copy = copy(Copying::There, 3)));
        holds(Stays::Changes, |w, at| w.is(at.helper, |it| it.copy = copy(Copying::Returns, 0)));
        holds(Stays::Changes, |w, at| w.is(at.helper, |it| it.copy = copy(Copying::Goes(Who::Me), 3)));
        // Nobody has counted them since its last turn.
        holds(Stays::Changes, |w, at| {
            w.is(at.helper, |it| (it.touched, it.copy) = (5, copy(Copying::There, 0)));
        });
        let mut w = World::new();
        let at = w.at;
        w.is(at.helper, |it| it.copy = copy(Copying::Taken, 3));
        assert_eq!(w.stays(), None, "they are there");
    }

    #[test]
    fn what_others_see_or_may_come_to_holds_it() {
        let person = |name: &str| Person { id: PersonId(Uuid::now_v7()), name: name.into() };
        let guest = || Guest { workspace: false, who: person("Guest"), may: May::Read, see: See::All, came: 0 };
        let room = |thing, guests, shared| Room {
            id: nova_model::RoomId::of(thing),
            rev: 0,
            thing,
            owner: person("Owner"),
            guests,
            shared,
            agents: None,
            open: vec![],
            me: None,
        };
        let grant = |thing, made, came| Grant {
            thing,
            space: None,
            name: "Guest".into(),
            may: May::Read,
            see: See::All,
            after: 0,
            made,
            begun: Default::default(),
            came,
        };
        holds(Stays::Shared, |w, at| w.write(|s| s.put_room(room(at.own, vec![guest()], vec![]))));
        // Only invited, and for ten minutes.
        holds(Stays::Shared, |w, at| w.write(|s| s.keep("guest", Uuid::now_v7(), Some(&grant(at.own, s.now, None)))));
        let mut w = World::new();
        let at = w.at;
        w.write(|s| s.keep("guest", Uuid::now_v7(), Some(&grant(at.own, s.now - 3_600_000, None))));
        assert_eq!(w.stays(), None, "nobody came");
        // Its terminal stands in the room of another session.
        holds(Stays::Shared, |w, at| {
            let other = ThingId::new();
            let is = SharedIs::Terminal;
            let it = Shared { id: ItemId::new(), is, name: "Build".into(), from: Some(at.terminal), open: true };
            w.write(|s| {
                s.put_room(room(other, vec![guest()], vec![it]))?;
                s.keep("guest", Uuid::now_v7(), Some(&grant(other, 0, Some(1))))
            });
        });
    }

    /// Another session of the person, in which this is said.
    fn says(w: &mut World, text: String) -> ThingId {
        let other = ThingId::new();
        w.puts(other, thread(), None, Mark::Seen);
        w.write(|s| s.add(other, ItemId::new(), None, Body::Words { text, done: true }).map(drop));
        reads(w);
        other
    }

    fn reads(w: &mut World) {
        let finder = w.store.finder().unwrap();
        let mut open = finder.things().unwrap().0;
        open.retain(|it| it.is_thread() && !it.settled);
        w.links = Some(w.links.take().unwrap_or_default().of(&finder, w.at.nova, &open).unwrap());
    }

    #[test]
    fn what_another_open_session_leads_to_stays_until_that_one_is_away() {
        for form in ["[the till](nova:END)", "It stands in nova://END.", "Look at `nova:END`"] {
            let mut w = World::new();
            let end = tools::short(w.at.own.0);
            let other = says(&mut w, form.replace("END", &end));
            assert_eq!(w.stays(), Some(Stays::Linked), "{form}");
            w.is(other, |it| it.settled = true);
            assert_eq!(w.stays(), None, "{form}");
        }
        // To the page beside it, or to one that helped.
        holds(Stays::Linked, |w, at| drop(says(w, format!("See nova:{}", tools::short(at.page.0)))));
        holds(Stays::Linked, |w, at| drop(says(w, format!("See nova:{}", tools::short(at.helper.0)))));
        // A name, or what the session says of itself, leads nowhere.
        let mut w = World::new();
        let end = tools::short(w.at.own.0);
        says(&mut w, format!("nova {end}, nova:computer and {end}"));
        let own = w.at.own;
        w.write(|s| s.add(own, ItemId::new(), None, message(Sent::Taken)).map(drop));
        let body = Body::Words { text: format!("I am nova:{end}"), done: true };
        w.write(|s| s.add(own, ItemId::new(), None, body).map(drop));
        // Nova names each that it began.
        let (nova, body) = (w.at.nova, Body::Words { text: format!("I began nova:{end}"), done: true });
        w.write(|s| s.add(nova, ItemId::new(), None, body).map(drop));
        reads(&mut w);
        assert_eq!(w.stays(), None);
        // Nobody could look.
        w.links = None;
        assert_eq!(w.stays(), Some(Stays::Linked));
    }

    #[test]
    fn what_a_plan_a_routine_or_a_pinned_page_leads_to_stays() {
        let link = |at: Ids| format!("Go on with nova:{}", tools::short(at.own.0));
        holds(Stays::Linked, |w, at| {
            let other = says(w, "A plan".into());
            let mut plan = Plan::new(other, 0);
            plan.steps = vec![Step { state: State::Done, ..Step::new(StepId::new(), &link(at)) }];
            w.write(|s| s.put_plan(plan));
        });
        holds(Stays::Linked, |w, at| {
            let new = Routine::new(RoutineId::new(), link(at), When::Every { minutes: 60 }, None, 0);
            w.write(|s| s.put_routine(new));
        });
        holds(Stays::Linked, |w, at| {
            let page = ThingId::new();
            let url = format!("https://shop.example/#nova:{}", tools::short(at.own.0));
            w.puts(page, Kind::Page { url, profile: Profile::Mine }, None, Mark::Idle);
            reads(w);
            assert_eq!(w.stays(), None, "it is not pinned");
            w.is(page, |it| it.pinned = true);
            reads(w);
        });
    }

    #[test]
    fn the_run_that_a_routine_is_at_stays() {
        holds(Stays::Routine, |w, at| {
            let new = Routine::new(RoutineId::new(), "Read the mail".into(), When::Every { minutes: 60 }, None, 0);
            let run = Run {
                thing: Some(at.own),
                at: 0,
                late: None,
                day: None,
                minute: None,
                by: None::<Pick>,
                took: None,
                cost: None,
                came: Came::Runs,
            };
            w.write(|s| s.put_routine(Routine { runs: vec![run], ..new }));
        });
    }

    #[test]
    fn what_is_pinned_stays() {
        holds(Stays::Pinned, |w, at| w.is(at.own, |it| it.pinned = true));
        holds(Stays::Pinned, |w, at| w.is(at.page, |it| it.pinned = true));
    }

    #[test]
    fn only_a_session_of_the_person_goes_by_itself() {
        let mut w = World::new();
        let at = w.at;
        for id in [at.nova, at.helper, at.page, at.terminal, ThingId::new()] {
            assert_eq!(w.why(id), Some(Stays::Other));
        }
        w.is(at.own, |it| it.settle(true));
        assert_eq!(w.stays(), Some(Stays::Other), "it is away");
        // What Nova started for the person is a session like any other.
        let theirs = ThingId::new();
        w.puts(theirs, thread(), Some(at.nova), Mark::Seen);
        assert_eq!(w.why(theirs), None);
    }

    #[test]
    fn what_a_later_version_put_there_holds_it() {
        holds(Stays::Unsure, |w, at| {
            let new = ThingId::new();
            w.puts(new, Kind::Unknown(serde_json::json!({"drawing": 1})), Some(at.own), Mark::Idle);
        });
    }

    #[test]
    fn a_store_that_does_not_answer_holds_it() {
        let mut w = World::new();
        w.write(|s| s.keep("guest", Uuid::now_v7(), Some(&"no grant at all")));
        assert_eq!(w.stays(), Some(Stays::Unsure));
    }
}
