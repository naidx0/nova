//! What a guest's window gets. The door names one invitation, and no field that the window sends can change it. What is not
//! for them is left out here, before there are any bytes: no name, no count, no place where something was.

use super::*;
use crate::accounts::plain;
use nova_link::Stream;
use nova_model::{
    Body, HostId, Person, PersonId, Who, Why, Work, Workspace,
    rooms::{DoRoom, See, SharedIs},
};
use rooms::{ANOTHER, Grant};
use std::{
    io,
    sync::atomic::{AtomicBool, Ordering},
    task::{Context, Poll},
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

pub fn forbidden() -> No {
    no(NoCode::Forbidden, "This isn't shared in this session.")
}

/// Instead of why the account of the owner was refused.
const NOT_FOR_GUESTS: &str = "The agent couldn't continue.";

/// Who is signed in, and what they pay for.
fn is_of_the_account(it: &nova_model::Ended) -> bool {
    use nova_model::Reason;
    let Why::Failed(words) = &it.why else { return matches!(it.why, Why::Limit { .. }) };
    let of = |reason| {
        use Reason::{Limit, NoModel, NoPlan, OtherAccount, SignedOut};
        [Limit, NoModel, NoPlan, OtherAccount, SignedOut].contains(&reason)
    };
    // An engine from before wrote no reason beside it.
    it.reason.is_some_and(of) || of(Reason::of(None, words)) || words == nova_model::WHICH_ACCOUNT
}

/// The one who sits at a window that came in by an invitation.
pub struct Guest {
    pub id: PersonId,
    pub grant: Grant,
    owner: Person,
    /// A person gave the thread its name. Else that comes from its first words, which may be from before they came.
    named: HashSet<ThingId>,
    /// They go by themselves, so there is time for a last answer.
    leaves: bool,
    /// What they can call behind `@`.
    there: rooms::There,
    /// The terminals that are in the room for them.
    terminals: Vec<ThingId>,
    /// Those that were, until their window knows that they are not, and until the terminal does.
    gone: Vec<ThingId>,
    pub closed: Vec<ThingId>,
    /// Counts what this window was sent. The host's own count would tell how much goes on elsewhere.
    rev: Rev,
    shut: Shut,
}

/// Once this is set no byte goes out any more, also not of a frame that is on its way.
#[derive(Clone, Default)]
pub struct Shut(Arc<AtomicBool>);

struct Gate(Box<dyn Stream>, Shut);

impl Shut {
    pub fn gate(&self, stream: Box<dyn Stream>) -> Box<dyn Stream> {
        Box::new(Gate(stream, self.clone()))
    }

    fn check(&self) -> io::Result<()> {
        if self.0.load(Ordering::Acquire) { Err(io::ErrorKind::PermissionDenied.into()) } else { Ok(()) }
    }
}

impl AsyncRead for Gate {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        self.1.check()?;
        Pin::new(&mut self.0).poll_read(cx, buf)
    }
}

impl AsyncWrite for Gate {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        self.1.check()?;
        Pin::new(&mut self.0).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.1.check()?;
        Pin::new(&mut self.0).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.1.check()?;
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

fn names(w: &Write, grant: &Grant) -> nova_store::Result<HashSet<ThingId>> {
    let mut named = HashSet::new();
    for id in grant.sessions() {
        if grant.cutoff(id) != Some(0) && w.renamed(id)? {
            named.insert(id);
        }
    }
    Ok(named)
}

/// Lets a guest in, when the invitation is good.
pub fn enter(host: &Arc<Host>, id: PersonId, shut: Shut) -> Option<Guest> {
    let ((grant, owner), named, terminals, there) = host
        .write(Keep::Disk, |w| {
            let came = rooms::enters(w, id)?;
            let Some((grant, owner)) = came else { return Ok(None) };
            let terminals = rooms::terminals(w, &grant)?;
            let named = names(w, &grant)?;
            let there = rooms::there(w, &grant)?;
            Ok(Some(((grant, owner), named, terminals, there)))
        })
        .ok()??;
    Some(Guest { id, grant, owner, named, leaves: false, there, terminals, gone: vec![], closed: vec![], rev: 0, shut })
}

/// The few requests that may enter the usual handlers. Answer the others here.
pub fn pass(host: &Arc<Host>, window: u64, guest: PersonId, line: &Line, up: &Up) -> bool {
    let answer = match up {
        Up::Watch { .. } => return true,
        Up::Open { .. } | Up::Close { .. } => return true,
        Up::Do(it) => {
            let leaves = matches!(it.act, Act::Room(DoRoom::Leave { .. }));
            if let Some(guest) = host.core().windows.get_mut(&window).and_then(|w| w.guest.as_mut()) {
                guest.leaves = leaves;
            }
            let done = Down::Done { id: it.id, outcome: host.act(it, true, Some(guest)) };
            if leaves && matches!(done, Down::Done { outcome: Outcome::Ok, .. }) {
                line.end(Out::words(&done).ok());
                return false;
            }
            done
        }
        Up::Terminal { thing, up } => {
            // Under the lock, so that it cannot be ended between the look and the word to the terminal.
            let core = host.core();
            let guest = core.windows.get(&window).and_then(|w| w.guest.as_ref());
            if guest.is_some_and(|g| g.terminals.contains(thing)) {
                host.look_at_terminal(&core, window, line, *thing, up.clone());
            }
            return false;
        }
        Up::Get { id, get: Get::Older { thing, before: 0, count: 0, .. } } if thing.0.is_nil() => {
            Down::Got { id: *id, got: Ok(Got::Older { items: vec![], older: false }) }
        }
        Up::Get { get: Get::Older { .. } | Get::Shared { .. }, .. } => return true,
        Up::Get { id, get: Get::Agents } => Down::Got { id: *id, got: Ok(Got::Agents(vec![])) },
        Up::Get { id, .. } => Down::Got { id: *id, got: Err(forbidden()) },
        _ => return false,
    };
    say(line, &answer);
    false
}

/// Somebody was let go, or may something else now. Before anything else goes out.
pub fn look_again(core: &mut Core) {
    let Core { store, windows, .. } = core;
    for window in windows.values_mut() {
        let Some(guest) = &mut window.guest else { continue };
        let now = store.write(Keep::Soon, |w| {
            let Some(grant) = rooms::grant(w, guest.id)? else { return Ok(None) };
            Ok(Some((
                grant.owner(w)?,
                names(w, &grant)?,
                rooms::terminals(w, &grant)?,
                rooms::there(w, &grant)?,
                grant,
            )))
        });
        match now {
            Ok((Some((owner, named, terminals, there, grant)), _)) => {
                for id in guest.grant.sessions().filter(|id| grant.cutoff(*id).is_none()) {
                    window.open.remove(&id);
                    guest.gone.push(id);
                }
                let over: Vec<_> = guest.terminals.iter().filter(|t| !terminals.contains(t)).copied().collect();
                guest.gone.extend(&over);
                guest.closed.extend(over);
                (guest.terminals, guest.there) = (terminals, there);
                (guest.grant, guest.owner, guest.named) = (grant, owner, named);
            }
            // Also when it cannot be read: not known is no.
            _ => {
                if !guest.leaves {
                    guest.shut.0.store(true, Ordering::Release);
                    window.line.end(None);
                }
                window.watches = false;
                window.open.clear();
            }
        }
    }
}

/// Leaves out of a row what came before then. That it works or waits is so now, whenever that began.
fn only_since(t: &mut Thing, then: Ms) {
    // Who answers was chosen before they came. Who answers them stands in the talk.
    (t.kind, t.asked, t.answers) = (Kind::Thread { pick: None }, None, None);
    (t.role, t.steps, t.part) = (String::new(), 0, None);
    // The sums of the hours do not tell what was when.
    t.times.hours.clear();
    t.times.last.retain(|it| it.until.is_none_or(|until| until > then));
    t.times.last.iter_mut().for_each(|it| it.from = it.from.max(then));
    if t.times.heard > 0 {
        t.times.heard = t.times.heard.max(then);
    }
    (t.did, t.again) = (t.did.filter(|at| *at > then), t.again.filter(|at| *at > then));
    // How it ended before. Words of a person move the time of one that had stopped, and it did not stop again.
    let ended = t.times.last.is_empty() && (t.touched <= then || t.mark == Mark::Stopped);
    if ended && !t.busy() {
        (t.mark, t.limit) = (Mark::Idle, None);
    }
    (t.made, t.touched) = (t.made.max(then), t.touched.max(then));
}

impl Guest {
    pub fn welcome(&self, host: &Host) -> Down {
        // Never reuse the full computer's cached views or point at its main agent.
        let mut me = host.me.clone();
        me.id = HostId(Uuid::new_v5(&me.id.0, self.id.0.as_bytes()));
        me.name.clone_from(&self.owner.name);
        Down::Welcome { protocol: PROTOCOL, host: me, start: host.start, nova: ThingId(Uuid::nil()) }
    }

    /// Whether what stands at this place of the talk is for them.
    pub fn sees(&self, thing: ThingId, n: u64) -> bool {
        self.grant.cutoff(thing).is_some_and(|after| n > after)
    }

    /// The rows that are for them, under the next number of their own.
    pub fn rows(&mut self, all: &[Row]) -> (Rev, Vec<Row>) {
        let rev = self.rev + 1;
        let space = WorkspaceId(Uuid::new_v5(&self.id.0, b"shared"));
        let mut visible: Vec<_> = self.gone.drain(..).map(|t| Row::Gone(Gone::Thing(t))).collect();
        let mut sent_space = false;
        for row in all {
            match row {
                Row::Thing(t) if self.grant.cutoff(t.id).is_some() && t.is_thread() => {
                    let mut t = t.clone();
                    (t.from, t.with, t.group, t.rights, t.pinned, t.rev) = (None, None, None, None, false, rev);
                    t.workspace = space;
                    if self.grant.space.is_some() {
                        t.group = Some(self.owner.name.clone());
                    }
                    (t.goal, t.call) = (None, None);
                    (t.allowed, t.forbidden) = (false, None);
                    t.waiting = nova_model::Waiting::default();
                    if self.grant.cutoff(t.id) != Some(0) {
                        if !self.named.contains(&t.id) {
                            t.name = "Room".into();
                        }
                        let then = self.grant.since(t.id);
                        only_since(&mut t, then);
                    }
                    // With which sign-in of the owner somebody answers is theirs.
                    if let Kind::Thread { pick: Some(pick) } = &mut t.kind {
                        *pick = plain(pick);
                    }
                    t.answers = t.answers.as_ref().map(plain);
                    t.times.later = None;
                    // It counts what was said before they came, too.
                    (t.fill, t.at_it, t.spoke, t.moment) = (None, None, None, None);
                    crate::commands::hide(&mut t);
                    // How many sign-ins the owner has is theirs, too.
                    (t.background, t.works, t.branch, t.copy, t.account) = (None, None, None, None, None);
                    (t.only, t.plan_off, t.forked) = (None, None, None);
                    // Which other session of the owner it took over from, and how far its work is.
                    (t.relay, t.elsewhere) = (nova_model::Relay::default(), None);
                    // On which computer it ran, in which folder and as whom before.
                    (t.ran, t.cloud, t.follows) = (vec![], false, None);
                    // How full it is, and until when a plan of the owner has nothing left. That it waits its messages say.
                    (t.lacks, t.limit) = (None, None);
                    // When the owner put it away, and which of their programs began it.
                    (t.settled_at, t.caller) = (None, None);
                    // For which of their words it was started.
                    t.batch = None;
                    // Which computers the owner has, too.
                    t.on = None;
                    // It can hold what came before they did, or what only the owner may answer.
                    t.line = match t.mark {
                        Mark::Working { work, .. } => match work {
                            Work::Think => "Thinking",
                            Work::Read => "Reading",
                            Work::Write => "Editing",
                            Work::Run => "Running",
                            Work::Help => "Asking an agent",
                        },
                        _ => "",
                    }
                    .into();
                    if !sent_space {
                        let shared = Workspace::new(t.workspace, "Shared".into(), None, t.made);
                        visible.push(Row::Workspace(Workspace { rev, ..shared }));
                        sent_space = true;
                    }
                    visible.push(Row::Thing(t));
                }
                Row::Thing(t) if self.terminals.contains(&t.id) => {
                    let mut t = t.clone();
                    (t.from, t.with, t.group, t.pinned, t.rev, t.line) = (None, None, None, false, rev, String::new());
                    t.on = None;
                    t.workspace = space;
                    visible.push(Row::Thing(t));
                }
                Row::Room(room) if self.grant.cutoff(room.thing).is_some() => {
                    let mut room = room.clone();
                    (room.rev, room.me, room.shared) = (rev, Some(self.id), vec![]);
                    let (agents, open) = self.there.get(&room.thing).cloned().unwrap_or_default();
                    (room.agents, room.open) = (Some(agents), open);
                    for it in room.open.iter_mut().filter(|it| it.is != SharedIs::Terminal) {
                        it.from = None;
                    }
                    // That others see more would say that there is more.
                    for g in &mut room.guests {
                        g.see = See::FromNow;
                        g.workspace &= g.who.id == self.id;
                    }
                    visible.push(Row::Room(room));
                }
                Row::Gone(Gone::Thing(id)) if self.grant.cutoff(*id).is_some() => visible.push(row.clone()),
                _ => {}
            }
        }
        if !visible.is_empty() {
            self.rev = rev;
        }
        (self.rev, visible)
    }

    /// The same for what is in the thread. Places are counted from where they came in, and `Me` is them.
    pub fn items(&mut self, items: Vec<Item>) -> (Rev, Vec<Item>) {
        let rev = self.rev + 1;
        let mine = items.into_iter().filter(|i| self.sees(i.thing, i.n));
        let items = mine.map(|mut item| {
            (item.rev, item.n) = (rev, item.n - self.grant.cutoff(item.thing).unwrap_or_default());
            match &mut item.body {
                Body::Said(said) => {
                    said.files.clear();
                    said.pick = said.pick.as_ref().map(plain);
                    said.answers.clear();
                    if !matches!(&said.by, Who::Person(by) if by.id == self.id) {
                        said.chosen.clear();
                    }
                    if let Who::Agent(from) = said.by {
                        said.text = rooms::told_to_others(&said.text, from == item.thing);
                    }
                    said.by = match &said.by {
                        Who::Me => Who::Person(self.owner.clone()),
                        Who::Person(by) if by.id == self.id => Who::Me,
                        Who::Person(by) => Who::Person(by.clone()),
                        Who::Agent(_) => Who::Person(Person { id: PersonId(Uuid::nil()), name: ANOTHER.into() }),
                        Who::Caller(_) => Who::Person(Person { id: PersonId(Uuid::nil()), name: "Another app".into() }),
                    };
                }
                // What a command printed can hold anything. That it ran is enough, and its key stays with the owner.
                Body::Call(call) => {
                    if call.tool == nova_model::Tool::Run {
                        call.knows_its_tests();
                        call.target = nova_model::shown_command(&call.target);
                        // Why it failed can say it once more.
                        call.result = nova_model::shown_line(&call.result);
                    }
                    call.out.clear();
                    call.inked.clear();
                    call.at.clear();
                    (call.picture, call.helper) = (None, None);
                    if matches!(call.state, nova_model::CallState::Running | nova_model::CallState::CutOff) {
                        call.result.clear();
                    }
                }
                Body::Shared(it) if it.is != SharedIs::Terminal || !it.open => it.from = None,
                Body::Speaks(who) => *who = plain(who),
                Body::Ended(it) => {
                    it.agent = nova_model::of_account(&it.agent).0.into();
                    // Where an agent read can be a place of the owner alone.
                    it.read = None;
                    // They come from what a command printed, with the command.
                    it.numbers.clear();
                    // What the owner was shown can be any file of theirs, and any site that runs.
                    let made = &it.made;
                    it.shown.take_if(|it| !made.contains(it));
                    it.sites.retain(|site| made.iter().any(|it| nova_model::files::door(it) == Some(site.port)));
                    // What the account of the owner has or lacks is theirs.
                    if is_of_the_account(it) {
                        it.why = Why::Failed(NOT_FOR_GUESTS.into());
                    }
                    // Its name can be that of one of the owner alone.
                    if it.reason == Some(nova_model::Reason::File) {
                        it.why = Why::Failed(nova_model::Reason::File.says("The agent", ""));
                    }
                    it.reason = None;
                    // It names the files of steps from before they came. Each step says for itself what it did.
                    it.plan = None;
                }
                Body::Words { text, done: true } => crate::sources::bare(text),
                // That is from before the invitation, too.
                Body::Compacted(it) => it.says.clear(),
                Body::Note(text) => {
                    // Why not can be of the account of the owner. That it could not they hear.
                    for of in ["Couldn't compact memory", " couldn't start."] {
                        if let Some((before, _)) = text.split_once(of) {
                            *text = format!("{before}{}.", of.trim_end_matches('.'));
                        }
                    }
                }
                Body::Did(_) | Body::Unknown(_) => {
                    item.body = Body::Note("Only the owner can see this.".into());
                }
                Body::Ask(a) if !a.is_for_a_room() => {
                    item.body = Body::Note("The owner needs to review this request.".into());
                }
                _ => {}
            }
            item
        });
        let visible: Vec<_> = items.collect();
        if !visible.is_empty() {
            self.rev = rev;
        }
        (self.rev, visible)
    }

    /// Gives a window its part of the news. Nothing at all when there is none.
    pub fn news(&mut self, line: &Line, down: &Down) -> bool {
        let out = match down {
            Down::Rows { rows, anew, .. } => {
                let (rev, rows) = self.rows(rows);
                if rows.is_empty() {
                    return line.behind();
                }
                Out::words(&Down::Rows { rev, rows, anew: *anew })
            }
            Down::Items { thing, items, older, anew, .. } => {
                let (rev, items) = self.items(items.clone());
                if items.is_empty() {
                    return line.behind();
                }
                Out::words(&Down::Items { thing: *thing, rev, items, older: *older, anew: *anew })
            }
            Down::Grow { thing, .. } if self.grant.cutoff(*thing).is_some() => Out::words(down),
            _ => return line.behind(),
        };
        let Ok(out) = out else { return true };
        // As for the owner: see `Core::send`.
        let talk = matches!(down, Down::Items { .. } | Down::Grow { .. });
        line.news(if talk { out.ahead() } else { out });
        line.behind()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guest(thing: ThingId, after: u64) -> Guest {
        let see = if after == 0 { See::All } else { See::FromNow };
        let may = nova_model::rooms::May::Read;
        let (name, made, begun) = (String::new(), CAME, Default::default());
        let grant = Grant { thing, space: None, name, may, see, after, made, begun, came: Some(CAME) };
        Guest {
            id: PersonId::new(),
            grant,
            owner: Person { id: PersonId::new(), name: String::new() },
            named: HashSet::new(),
            leaves: false,
            there: rooms::There::new(),
            terminals: vec![],
            gone: vec![],
            closed: vec![],
            rev: 0,
            shut: Shut::default(),
        }
    }

    const CAME: Ms = 10 * nova_model::times::HOUR;

    /// Another computer of the owner.
    fn another() -> nova_model::afar::On {
        let host = nova_model::Host {
            id: HostId(Uuid::from_u128(7)),
            name: "The owner's tower".into(),
            system: "linux".into(),
            laptop: false,
            made: None,
            version: "1".into(),
        };
        nova_model::afar::On { host, nick: Some("Tower".into()), away: None, lost: false }
    }

    /// Every field stands here by its name, so that a new one asks what a guest may know of it.
    #[test]
    fn no_field_of_the_row_tells_a_guest_what_was_before_they_came() {
        use nova_model::{AtLimit, Pick, times::Stretch};
        let id = ThingId::new();
        let pick = Pick { agent: "claude@2".into(), model: Some("opus".into()), effort: Some("high".into()) };
        let stretch = |from, until| Stretch { from, until, waits: false };
        let mut was = Thing {
            asked: Some("the early secret".into()),
            line: "The early secret".into(),
            mark: Mark::Stopped,
            limit: Some(AtLimit { until: Some(CAME + 1) }),
            role: "secret".into(),
            steps: 7,
            part: Some("the early secret".into()),
            did: Some(CAME - 1),
            again: Some(CAME - 1),
            answers: Some(pick.clone()),
            account: Some("claude@2".into()),
            at_it: Some(pick.clone()),
            spoke: Some(CAME - 1),
            moment: Some(CAME - 1),
            settled_at: Some(CAME - 1),
            caller: Some(nova_model::Caller { id: nova_model::CallerId::new(), name: "The early secret".into() }),
            ran: vec![nova_model::Ran {
                at: CAME - 1,
                host: nova_model::Host {
                    id: nova_model::HostId::new(),
                    name: "The early secret".into(),
                    system: "macos".into(),
                    laptop: true,
                    made: None,
                    version: "1".into(),
                },
                pick: pick.clone(),
                model: None,
                folder: "/home/me/secret".into(),
                lies: None,
                rights: None,
                account: None,
            }],
            on: Some(Box::new(another())),
            cloud: true,
            elsewhere: Some(Box::new(nova_model::Elsewhere {
                host: another().host,
                nick: None,
                thing: ThingId::new(),
                way: nova_model::Leaving::Went,
            })),
            plan_off: Some(uuid::Uuid::new_v4()),
            forked: Some(Box::new(nova_model::Forked {
                from: ThingId::new(),
                n: 3,
                fresh: true,
                left: "The early secret".into(),
                apart: true,
            })),
            task: 7,
            follows: Some("The early secret".into()),
            batch: Some(nova_model::BatchId::new()),
            commands: vec!["the early secret".into()],
            ..Thing::new(id, WorkspaceId::new(), Kind::Thread { pick: Some(pick) }, "The early secret".into(), 1)
        };
        was.touched = CAME - 1;
        was.times.last = vec![stretch(CAME - 9, Some(CAME - 1))];
        was.times.hours = vec![(9, 8)];
        let row = |after: u64, was: &Thing| {
            let (_, rows) = guest(id, after).rows(&[Row::Thing(was.clone())]);
            let made = rows.iter().find_map(|it| if let Row::Workspace(it) = it { Some(it.made) } else { None });
            (rows.into_iter().find_map(|it| if let Row::Thing(it) = it { Some(it) } else { None }).unwrap(), made)
        };
        let (got, space) = row(1, &was);
        #[rustfmt::skip]
        let Thing {
            id: _, rev: _, workspace: _, kind, name, asked, line, mark, limit, settled: _, made, touched, from, inside,
            on, call, without, role, steps, behind, extra, wanted, shut, person, with, group, rights, forbidden, asks_may,
            pinned, waits, lacks, part, did, again, routine, times, fill, answers, account, at_it, spoke, background, allowed,
            works, branch, copy, goal, lasting, nick, face, tidy, tidied, by_itself, panels, heads, board, unnamed, stays, renews,
            browser, differs, before, only, waiting, relay, settled_at, caller, commands, ran, cloud, follows, batch, plan_off, moment, forked,
            elsewhere,
            task,
        } = got;
        assert_eq!((kind, &*name, asked, &*line), (Kind::Thread { pick: None }, "Room", None, ""));
        assert_eq!(space, Some(CAME));
        assert_eq!((mark, limit, made, touched, did, again), (Mark::Idle, None, CAME, CAME, None, None));
        assert_eq!((times, answers, account, at_it, spoke, fill), (Default::default(), None, None, None, None, None));
        assert_eq!((settled_at, caller, ran, batch, plan_off, moment), (None, None, vec![], None, None, None));
        assert_eq!(forked, None, "which one it began with is the owner's");
        assert_eq!(task, 7, "it begins anywhere, so it does not tell how much was done before");
        assert_eq!((&*role, steps, part, routine), ("", 0, None, None));
        assert_eq!((from, call, with, group, rights, forbidden), (None, None, None, None, None, None));
        assert_eq!((background, works, branch, copy, goal, only), (None, None, None, None, None, None));
        assert_eq!(commands, ["a command"], "that it waits is no secret, and for what is one");
        assert_eq!((cloud, follows, lacks), (false, None, None));
        assert_eq!((on, elsewhere), (None, None), "which computers the owner has is theirs");
        assert_eq!((lasting, nick, face, tidy, panels, heads, board), (vec![], None, None, None, None, None, None));
        assert_eq!((differs, before), (vec![], Vec::<String>::new()));
        assert!(browser == Default::default() && waiting.is_empty() && relay.is_empty());
        assert!(![inside, without, behind, extra, wanted, shut, person, asks_may].contains(&true));
        assert!(![pinned, waits, allowed, tidied, by_itself, unnamed, stays, renews].contains(&true));

        // It goes on since before they came: that it does is so now, since when is not theirs.
        let mut runs = Thing { mark: Mark::Working { work: Work::Think }, ..was.clone() };
        runs.times.last.push(stretch(CAME - 1, None));
        runs.times.heard = CAME - 1;
        let (got, _) = row(1, &runs);
        assert_eq!((got.mark, &*got.line), (runs.mark, "Thinking"));
        assert_eq!((got.times.last, got.times.heard, got.did), (vec![stretch(CAME, None)], CAME, None));

        // What was after they came is theirs.
        let mut then = Thing { touched: CAME + 9, ..was.clone() };
        then.times.last.push(stretch(CAME + 2, Some(CAME + 9)));
        let (got, _) = row(1, &then);
        assert_eq!((got.mark, got.limit, got.touched), (then.mark, None, CAME + 9), "its plan is of the owner");
        assert_eq!(got.times.last, [stretch(CAME + 2, Some(CAME + 9))]);

        // Whoever sees all gets all of this.
        let (got, space) = row(0, &was);
        assert_eq!((&got.name, &got.asked), (&was.name, &was.asked));
        // Who answers, but not with which sign-in of the owner.
        let bare = Pick { agent: "claude".into(), model: Some("opus".into()), effort: Some("high".into()) };
        assert_eq!((got.kind, got.answers), (Kind::Thread { pick: Some(bare.clone()) }, Some(bare)));
        assert_eq!((got.mark, got.limit, got.made, got.touched), (was.mark, None, 1, CAME - 1));
        assert_eq!((got.times, space), (was.times, Some(1)));
        assert_eq!((got.role, got.steps, got.part, got.did, got.again), (was.role, 7, was.part, was.did, was.again));
        assert_eq!(got.on, None, "that is not of before, it is of the owner");
    }

    /// How many sign-ins the owner has, and with which one a turn went, is theirs. Agent and model are not.
    #[test]
    fn no_item_tells_a_guest_which_sign_in_answered() {
        use nova_model::{Ended, Pick, Said, Sent, Why};
        let thing = ThingId::new();
        let pick = Pick { agent: "claude@2".into(), model: Some("opus".into()), effort: Some("high".into()) };
        let said = Said {
            by: Who::Me,
            text: "Hello".into(),
            files: vec![],
            pick: Some(pick.clone()),
            sent: Sent::Taken,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        };
        let ended = Ended {
            why: Why::Done,
            took: 1,
            spent: None,
            model: Some("opus".into()),
            agent: "claude@2".into(),
            wrote: vec![],
            changed_at: None,
            reason: None,
            seen: None,
            numbers: vec![],
            made: vec![],
            listed: vec![],
            sites: vec![],
            shown: None,
            goes_on: None,
            steered: None,
            pays: false,
            gave_up: None,
            plan: None,
            offers: None,
            read: Some(nova_model::sources::Read::default().into()),
        };
        let item = |body| Item { id: ItemId::new(), thing, n: 2, rev: 1, at: 0, run: None, stands: None, body };
        let all = vec![item(Body::Said(said)), item(Body::Speaks(pick)), item(Body::Ended(ended))];
        let (_, items) = guest(thing, 1).items(all);
        let words = serde_json::to_string(&items).unwrap();
        assert!(!words.contains("claude@2"), "{words}");
        assert_eq!((words.matches("claude").count(), words.matches("opus").count()), (3, 3), "{words}");
    }

    /// Where an agent of the owner read can be a place of theirs alone, and a number that leads nowhere says nothing.
    #[test]
    fn no_item_tells_a_guest_where_an_agent_read() {
        use nova_model::{
            Ended,
            sources::{Kept, Page, Seen},
        };
        let thing = ThingId::new();
        let mut kept = Kept::default();
        kept.takes(Page::new(&Seen { address: "https://ours.example/plans".into(), ..Seen::default() }, 1));
        let ended = Ended { read: Some(kept.since(0, &[1].into()).into()), ..Ended::default() };
        let item = |body| Item { id: ItemId::new(), thing, n: 2, rev: 1, at: 0, run: None, stands: None, body };
        let words = Body::Words { text: "It costs 4 euros [s1].".into(), done: true };
        let (_, items) = guest(thing, 1).items(vec![item(Body::Ended(ended)), item(words)]);
        assert!(!serde_json::to_string(&items).unwrap().contains("ours.example"));
        assert!(matches!(&items[1].body, Body::Words { text, .. } if text == "It costs 4 euros."), "{items:?}");
    }

    /// What the owner was shown can lie anywhere on their disk. A guest hears of it when the turn made it.
    #[test]
    fn a_guest_hears_of_what_was_shown_only_when_it_came_out_of_the_work() {
        use nova_model::{Ended, Site};
        let thing = ThingId::new();
        let shown = |it: &str| {
            let sites = [3000, 9000].map(|port| Site { port, name: format!("Site {port}") }).to_vec();
            let made = vec!["file:///shop/a.html".into(), "http://localhost:3000/".into()];
            let body = Body::Ended(Ended { made, sites, shown: Some(it.into()), ..Ended::default() });
            let item = Item { id: ItemId::new(), thing, n: 4, rev: 1, at: 0, run: None, stands: None, body };
            let Body::Ended(it) = guest(thing, 1).items(vec![item]).1.remove(0).body else { panic!("no end") };
            (it.shown, it.made.len(), it.sites.iter().map(|it| it.port).collect::<Vec<_>>())
        };
        let made = "file:///shop/a.html";
        assert_eq!(shown(made), (Some(made.into()), 2, vec![3000]));
        for own in ["file:///private/taxes.pdf", "http://localhost:9000/"] {
            assert_eq!(shown(own), (None, 2, vec![3000]), "{own}");
        }
    }

    /// A guest sees no command, so they see none of its numbers either.
    #[test]
    fn no_item_tells_a_guest_what_a_command_measured() {
        use nova_model::{Ended, proof::Measured};
        let thing = ThingId::new();
        let number = Measured {
            command: "cargo bench --secret".into(),
            name: "Private week".into(),
            before: "40".into(),
            after: "24".into(),
            unit: "ms".into(),
            runs: [1, 3],
        };
        let ended = Ended { numbers: vec![number], ..Ended::default() };
        let item =
            Item { id: ItemId::new(), thing, n: 4, rev: 1, at: 0, run: None, stands: None, body: Body::Ended(ended) };
        let (_, items) = guest(thing, 1).items(vec![item]);
        let words = serde_json::to_string(&items).unwrap();
        assert!(!words.contains("secret") && !words.contains("Private"), "{words}");
    }

    /// Why the account of the owner was refused is theirs.
    #[test]
    fn no_item_tells_a_guest_the_reason_of_a_refusal() {
        use nova_model::{Ended, Reason};
        let thing = ThingId::new();
        let body = Body::Ended(Ended { reason: Some(Reason::NoPlan), ..Ended::default() });
        let item = Item { id: ItemId::new(), thing, n: 4, rev: 1, at: 0, run: None, stands: None, body };
        let (_, items) = guest(thing, 1).items(vec![item]);
        assert!(matches!(&items[0].body, Body::Ended(it) if it.reason.is_none()), "{items:?}");
    }

    /// A whole plan is told under its last step, with the files of all of them. Who came in between sees only what was done since:
    /// each step says that for itself.
    #[test]
    fn no_item_tells_a_guest_what_a_plan_did_before_they_came() {
        use nova_model::{Ended, RunId, Through, Wrote};
        let thing = ThingId::new();
        let wrote = |path: &str| Wrote { path: path.into(), added: 1, removed: 0, new: true };
        let plan = Through {
            from: 1,
            turns: [RunId::new(); 2],
            steps: 2,
            helpers: 0,
            took: 1,
            files: vec![wrote("before.ts"), wrote("since.ts")],
            unsure: 0,
        };
        let ended = Ended { wrote: vec![wrote("since.ts")], plan: Some(plan.into()), ..Ended::default() };
        let item =
            Item { id: ItemId::new(), thing, n: 9, rev: 1, at: 0, run: None, stands: None, body: Body::Ended(ended) };
        let (_, items) = guest(thing, 5).items(vec![item]);
        let words = serde_json::to_string(&items).unwrap();
        assert!(words.contains("since.ts") && !words.contains("before.ts"), "{words}");
    }

    #[test]
    fn gate_a_guest_never_sees_the_commands_a_session_waits_for() {
        let thing = ThingId::new();
        let mut guest = guest(thing, 1);
        let row = Thing {
            mark: Mark::Fresh,
            commands: vec!["deploy --to private-host".into()],
            ..Thing::new(thing, WorkspaceId::new(), Kind::Thread { pick: None }, String::new(), 0)
        };
        let (_, rows) = guest.rows(&[Row::Thing(row)]);
        let seen = rows.iter().find_map(|row| if let Row::Thing(t) = row { Some(t.clone()) } else { None }).unwrap();
        assert!(!format!("{seen:?}").contains("private-host"), "what ran before the invitation is the owner's");
        assert_eq!(seen.fares(0), nova_model::Fares::Waits, "that it waits is no secret");
        // The same of a session that rests, and of one whose program only says how much still runs.
        for (runs, fares) in [(false, nova_model::Fares::Done), (true, nova_model::Fares::Waits)] {
            let runs =
                nova_model::Background { count: 1, names: vec!["deploy --to private-host".into()], serves: !runs };
            let row = Thing {
                mark: Mark::Fresh,
                background: Some(runs),
                ..Thing::new(thing, WorkspaceId::new(), Kind::Thread { pick: None }, String::new(), 0)
            };
            let (_, rows) = guest.rows(&[Row::Thing(row)]);
            let seen =
                rows.iter().find_map(|row| if let Row::Thing(t) = row { Some(t.clone()) } else { None }).unwrap();
            assert!(!format!("{seen:?}").contains("private-host"), "{seen:?}");
            assert_eq!(seen.fares(0), fares);
        }
        // What Nova says to the session itself names them, too.
        let command = crate::tools::data("command", "deploy --to private-host\nthen more");
        for (text, says) in [
            (format!("Your command ended with exit code 3.\n{command}"), "Your command ended with exit code 3."),
            (format!("{}\n{command}", nova_model::COMMAND_UNSEEN), nova_model::COMMAND_UNSEEN),
            (
                "It came.\n\n1a \"Builder\" still waits for: deploy --to private-host. It says:\n\nHalf is done".into(),
                "It came.\n\n1a \"Builder\" still waits for a command. It says:\n\nHalf is done",
            ),
        ] {
            let said = nova_model::Said {
                by: Who::Agent(thing),
                text,
                files: vec![],
                pick: None,
                sent: nova_model::Sent::Taken,
                answers: vec![],
                left_out: false,
                chosen: vec![],
            };
            let (id, body) = (nova_model::ItemId::new(), Body::Said(said));
            let item = Item { id, thing, n: 2, rev: 0, at: 0, run: None, stands: None, body };
            let (_, items) = guest.items(vec![item]);
            let Body::Said(said) = &items[0].body else { panic!("{items:?}") };
            assert_eq!(said.text, says);
        }
    }

    /// What an agent still knows is from before the invitation too.
    #[test]
    fn guest_sees_that_a_memory_was_compacted_but_not_what_is_in_it() {
        let thing = ThingId::new();
        let mut guest = guest(thing, 1);
        let item = serde_json::json!({"id": ItemId::new(), "thing": thing, "n": 2, "rev": 1, "at": 0, "run": null,
            "body": {"note": nova_model::SHORTENED},
            "compacted": {"was": 182_000, "now": 24_000, "says": "The key lies in /home/me/secret"}});
        let (_, items) = guest.items(vec![serde_json::from_value(item).unwrap()]);
        let seen = serde_json::to_value(&items[0]).unwrap();
        assert_eq!(seen["compacted"], serde_json::json!({"was": 182_000, "now": 24_000}));
    }

    #[test]
    fn guest_sees_the_command_but_not_live_output_or_background_names() {
        use nova_model::{Background, Call, CallState, Tool};
        let thing = ThingId::new();
        let mut guest = guest(thing, 1);
        let row = Thing {
            rev: 1,
            mark: Mark::Fresh,
            background: Some(Background { count: 1, names: vec!["before the invitation".into()], serves: false }),
            works: Some("/home/me/secret".into()),
            branch: Some("secret".into()),
            account: Some("claude@2".into()),
            copy: Some(nova_model::Copied { folder: "/home/me/secret".into(), ..Default::default() }.into()),
            ..Thing::new(thing, WorkspaceId::new(), Kind::Thread { pick: None }, String::new(), 0)
        };
        let (_, rows) = guest.rows(&[Row::Thing(row)]);
        let bare = |t: &Thing| {
            (&t.background, &t.works, &t.branch, &t.copy, &t.account) == (&None, &None, &None, &None, &None)
        };
        assert!(rows.iter().any(|row| matches!(row, Row::Thing(t) if bare(t))));
        let who = nova_model::Pick { agent: "claude@2".into(), model: Some("opus".into()), effort: None };
        let (_, items) = guest.items(vec![Item {
            id: ItemId::new(),
            thing,
            n: 2,
            rev: 1,
            at: 0,
            run: None,
            stands: None,
            body: Body::Speaks(who),
        }]);
        assert!(matches!(&items[0].body, Body::Speaks(who) if who.agent == "claude"));
        for state in [CallState::Running, CallState::CutOff] {
            let call = Call {
                tool: Tool::Run,
                target: "build".into(),
                result: "private output".into(),
                out: "private detail".into(),
                inked: vec!["\u{1b}1private detail".into()],
                at: "/home/me/secret".into(),
                helper: Some(ThingId::new()),
                state,
                took: None,
                ..Call::default()
            };
            let item =
                Item { id: ItemId::new(), thing, n: 2, rev: 1, at: 0, run: None, stands: None, body: Body::Call(call) };
            let (_, items) = guest.items(vec![item]);
            assert!(
                matches!(&items[0].body, Body::Call(call) if call.target == "build" && call.inked.is_empty() && (&*call.result, &*call.out, &*call.at, call.helper) == ("", "", "", None))
            );
        }
    }

    /// They get the first line of a command. Its tests can stand in another one, and what failed is red for them too.
    #[test]
    fn a_guest_sees_that_tests_failed_which_stand_in_another_line_of_their_command() {
        use nova_model::{Call, CallState, Tool};
        let thing = ThingId::new();
        for (typed, says) in [("cd shop\nnpm test 2>&1 | tail -5", "2 failed"), ("cd shop\ntail -5 old.log", "")] {
            let (target, result) = (typed.into(), "2 failed".into());
            let call = Call { tool: Tool::Run, target, result, state: CallState::Done, ..Call::default() };
            let (id, body) = (ItemId::new(), Body::Call(call));
            let item = Item { id, thing, n: 2, rev: 1, at: 0, run: None, stands: None, body };
            let (_, items) = guest(thing, 1).items(vec![item]);
            let Body::Call(call) = &items[0].body else { panic!("{items:?}") };
            assert!(!call.target.contains("old.log") && !call.target.contains("npm"), "{}", call.target);
            assert_eq!(call.own_result(), says, "{typed}");
        }
    }

    /// Its key does not leave the computer of the owner. What else has one is no command and comes as it is.
    #[test]
    fn gate_a_guest_never_reads_the_key_in_a_command() {
        use nova_model::{Call, CallState, Tool};
        let thing = ThingId::new();
        let mut guest = guest(thing, 1);
        let typed = "curl -H 'Authorization: Bearer made-up-9f8e7d' https://shop.example/orders";
        for (n, state) in [CallState::Running, CallState::Done, CallState::Failed].into_iter().enumerate() {
            let result = "Command failed: deploy --token made-up-9f8e7d".into();
            let call = Call { tool: Tool::Run, target: typed.into(), result, state, ..Call::default() };
            let (n, body) = (n as u64 + 2, Body::Call(call));
            let item = Item { id: ItemId::new(), thing, n, rev: n, at: 0, run: None, stands: None, body };
            let (_, items) = guest.items(vec![item]);
            let Body::Call(call) = &items[0].body else { panic!("a call") };
            assert_eq!(call.target, nova_model::shown_command(typed));
            assert!(!format!("{call:?}").contains("made-up"), "{call:?}");
        }
    }

    /// Which computers the owner has, and where in them something lies, also when Nova says it to the session itself.
    #[test]
    fn gate_a_guest_never_reads_on_which_computer_a_helper_worked() {
        let thing = ThingId::new();
        let mut guest = guest(thing, 1);
        let unpaired = "the computer Attic is not paired with this one any more. Nobody here knows what became of it, and it may still work there.";
        for (text, says) in [
            (
                "1a \"Builder\" is done:\n\nIt lies on the shelf\nWhat it changed lies on Attic, in its own copy: /home/me/x".into(),
                "1a \"Builder\" is done:\n\nIt lies on the shelf",
            ),
            ("1a \"Builder\" is done:\n\nBoth\nThese files lie on Attic, in /home/me".into(), "1a \"Builder\" is done:\n\nBoth"),
            ("1a \"Builder\" did not begin on Attic: pretend is not on Attic".into(), "1a \"Builder\" did not begin."),
            ("1a2b3c \"Builder\" did not begin on Attic: pretend is not there".into(), "Another agent did not begin."),
            ("1a \"Builder\" never got your message: Attic is away".into(), "1a \"Builder\" never got this message."),
            (format!("1a \"Builder\": {unpaired}"), "1a \"Builder\": nobody knows what came of it."),
            (
                "1a \"Builder\": Attic knows nothing of it any more. Nobody can say what came of it. Its talk stays here as it was.".into(),
                "1a \"Builder\": nobody knows what came of it.",
            ),
            ("The move did not begin on Monday: it rained".into(), "The move did not begin on Monday: it rained"),
        ] {
            let said = nova_model::Said {
                by: Who::Agent(thing),
                text,
                files: vec![],
                pick: None,
                sent: nova_model::Sent::Taken,
                answers: vec![],
                left_out: false,
                chosen: vec![],
            };
            let (id, body) = (nova_model::ItemId::new(), Body::Said(said));
            let item = Item { id, thing, n: 2, rev: 0, at: 0, run: None, stands: None, body };
            let (_, items) = guest.items(vec![item]);
            let Body::Said(said) = &items[0].body else { panic!("{items:?}") };
            assert_eq!(said.text, says);
        }
    }

    /// In a project with hundreds of sessions the list of a guest is long, too. What the talk says when it opens goes past
    /// that, so what was said there before may not stay behind: it would come as news over what is newer.
    #[tokio::test]
    async fn what_is_said_in_a_talk_keeps_its_order_while_the_list_of_a_guest_comes() {
        let thing = ThingId::new();
        let mut guest = guest(thing, 1);
        let (near, far) = tokio::io::duplex(1 << 20);
        let (_ear, line, goes) = nova_link::open(Box::new(near));
        let (mut ear, _line, _) = nova_link::open(Box::new(far));
        let rows = || Down::Rows { rev: 0, rows: vec![], anew: false };
        (0..2).for_each(|_| line.part(Out::words(&rows()).unwrap()));
        let says = |text: &str| {
            let body = Body::Words { text: text.into(), done: true };
            let item = Item { id: ItemId::new(), thing, n: 2, rev: 1, at: 0, run: None, stands: None, body };
            Down::Items { thing, rev: 1, items: vec![item], older: None, anew: false }
        };
        guest.news(&line, &says("before"));
        say_ahead(&line, &says("after"));
        tokio::spawn(goes);
        let mut heard = vec![];
        for _ in 0..4 {
            let down = serde_json::from_slice(&ear.frame().await.unwrap()).unwrap();
            if let Down::Items { items, .. } = down
                && let Body::Words { text, .. } = &items[0].body
            {
                heard.push(text.clone());
            }
        }
        assert_eq!(heard, ["before", "after"]);
    }
}
