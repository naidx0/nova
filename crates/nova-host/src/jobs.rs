//! What goes on for a session without its turn: servers and commands that its agent left running, and what runs in the
//! terminals that belong to it. The engine looks at the programs themselves, so it also sees what no agent told it.
//!
//! A session that is put away stops all of it, once its agent and its helpers are done. Brought back, it starts it again.

use crate::{
    Host, inside, loops,
    terminal::Shell,
    tools::{by_shell, did},
    turn::Order,
    words,
};
use nova_agents::{
    ends,
    pauses::{Asked, Pausing},
    runs::{self, Proc, Ran, bare},
};
use nova_model::{
    Body, Call, CallState, Down, Gone, Item, ItemId, Job, JobId, JobKind, JobState, Kind, Ms, Port, Rev, Row, Thing,
    ThingId, Tool, stopped, tools::What,
};
use nova_store::{Keep, Result, Write};
use std::{
    collections::{HashMap, HashSet},
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::{
    sync::Notify,
    task::spawn_blocking,
    time::{Instant, sleep, sleep_until, timeout},
};
use uuid::Uuid;

/// How often it looks while something may run, with a window to show it and without.
const LOOKS: Duration = Duration::from_secs(2);
const SELDOM: Duration = Duration::from_secs(10);
/// And at rest. When a program ends the system says so, and what a terminal shows is a reason to look again: so what is left
/// is one that begins to listen, or starts another, and writes that nowhere. The longer nothing happened the longer it may
/// wait, by a quarter of that time.
const RESTS: Duration = Duration::from_secs(60);
const PART: u32 = 4;
/// So long after a turn it does not rest: what was started in it may take a while to be there, and until then a shell of the
/// system does not show whose it is.
const COMES: Duration = Duration::from_secs(10);
/// While one is on its way out, or in.
const SOON: Duration = Duration::from_millis(250);
/// A command that is only starting is nothing to tell, and one that ends at once never was.
const YOUNG: Ms = 1_500;
/// By so much the start of a program can seem to move when the clock of its computer is put right.
const MOMENT: Ms = 2_000;
/// So long one that was started again has until its program is there.
const STARTS: Duration = Duration::from_secs(5);
/// So long one that was told to end may still be there. After that nothing could end it, and it runs.
const ENDS: Duration = Duration::from_secs(20);
/// So many steps back the call is looked for that began it. Mostly it is one of the last few.
const STEPS: u32 = 400;
const FEW: u32 = 10;
/// As much of a command as says which one it is.
const SAME: usize = 160;

/// One that is stopped, by its id. And a session that was put away and still has to stop what it left, or brought back and
/// has to start it.
const STOPPED: &str = "job";
const STOPS: &str = "stops";
/// False: it stopped although they had come back, and nobody told them yet.
const RESUMES: &str = "starts";

/// How often all programs of this computer were looked through.
#[cfg(feature = "pretend")]
pub static LOOKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[derive(Default)]
pub struct Jobs {
    known: Mutex<Known>,
    look: Arc<Notify>,
    /// One look at a time, or two would find the same one new.
    looking: tokio::sync::Mutex<()>,
    /// The last one, for whoever asks what else runs.
    seen: Mutex<Option<(Instant, Arc<runs::Look>)>>,
    /// The terminals that belong to a session, as of the last look, and that one of them showed something since.
    beside: Mutex<HashSet<ThingId>>,
    shows: Notify,
    /// The compilers of agents that stand still while memory is short.
    pauses: Pausing,
    /// What Windows has outside of the jobs of its programs, as the next engine finds it.
    #[cfg(windows)]
    left: Mutex<Vec<(u32, i64)>>,
}

#[derive(Default)]
struct Known {
    jobs: Vec<Job>,
    /// The programs behind those that run.
    ran: HashMap<JobId, Ran>,
    /// What began each program at the last look, and up to which change the sessions were read then.
    causes: Causes,
    seen: Rev,
    /// Started again, and its program is not there yet.
    starts: HashMap<JobId, Instant>,
    /// Told to end, and still there when nobody waited any longer: until when that may be, and whether its session was put
    /// away.
    ends: HashMap<JobId, (Instant, bool)>,
    /// What was told to end with a session, as it was. What comes of it is decided when the last of it is gone.
    left: HashMap<ThingId, Vec<Job>>,
    /// What answered at a port, and how often it was asked.
    pages: HashMap<(JobId, u16), (Option<String>, u8)>,
    read: bool,
}

/// This session and all that work for it, down to the last.
pub fn with_helpers(w: &Write, thing: ThingId) -> Result<Vec<ThingId>> {
    let (mut all, mut at) = (vec![thing], 0);
    while let Some(id) = all.get(at) {
        let more: Vec<_> = w.started_by(*id)?.into_iter().filter(|it| it.is_thread()).map(|it| it.id).collect();
        all.extend(more.into_iter().filter(|it| !all.contains(it)).collect::<Vec<_>>());
        at += 1;
    }
    Ok(all)
}

/// The settled ones of the sessions that this one helps.
pub fn whom_it_helps(w: &Write, thing: ThingId) -> Result<Vec<ThingId>> {
    let mut all = vec![];
    let mut at = w.thing(thing)?.filter(Thing::is_thread).and_then(|it| it.from);
    // No chain is longer. Two that name each other would be one without an end.
    for _ in 0..8 {
        let Some(it) = at.map(|id| w.thing(id)).transpose()?.flatten() else { break };
        at = it.from;
        all.extend(it.settled.then_some(it.id));
    }
    Ok(all)
}

/// The session was put away, or brought back. `Host::settles` does the rest.
pub fn settled(w: &mut Write, thing: ThingId, away: bool) -> Result<()> {
    w.keep(STOPS, thing.0, away.then_some(&true))?;
    if away && w.kept::<bool>(RESUMES, thing.0)? == Some(false) {
        return Ok(());
    }
    w.keep(RESUMES, thing.0, (!away).then_some(&true))
}

/// It was put away, and waits only for its agent and its helpers to be done.
pub fn goes_away(w: &Write, thing: ThingId) -> Result<bool> {
    Ok(w.kept::<bool>(STOPS, thing.0)?.is_some() && w.thing(thing)?.is_some_and(|it| it.settled))
}

/// Whether the call stands in the line of this program. The beginning is enough: a long one may have been cut.
fn began(it: &Ran, call: &Call) -> bool {
    it.says(&bare(&call.target).chars().take(SAME).collect::<String>())
}

/// The words with which a shell starts this again.
fn quoted(line: &[String]) -> String {
    let plain = |it: &&String| !it.is_empty() && it.chars().all(|c| c.is_alphanumeric() || "-_./:=@%+,~".contains(c));
    let word = |it: &String| if plain(&it) { it.clone() } else { format!("'{}'", it.replace('\'', "'\\''")) };
    line.iter().map(word).collect::<Vec<_>>().join(" ")
}

/// What was given to a shell, or the line itself. Windows keeps a line in one word.
fn words_of(line: &[String]) -> String {
    match line {
        [shell, flags, command, ..]
            if flags.starts_with('-') && flags.ends_with('c') && shell.trim_end_matches(".exe").ends_with("sh") =>
        {
            command.trim().into()
        }
        [one] => in_cmd(one).unwrap_or(one).trim().into(),
        _ => quoted(line),
    }
}

/// What `cmd` was given in such a line. One that is started again goes through `cmd` anyway.
fn in_cmd(line: &str) -> Option<&str> {
    let line = line.trim();
    let (program, mut rest) = match line.strip_prefix('"') {
        Some(line) => line.split_once('"')?,
        None => line.split_once(' ')?,
    };
    let name = program.rsplit(['\\', '/']).next()?.to_ascii_lowercase();
    if name.trim_end_matches(".exe") != "cmd" {
        return None;
    }
    loop {
        let (flag, more) = rest.trim_start().split_once(' ')?;
        rest = more.trim();
        match flag.to_ascii_lowercase().as_str() {
            "/c" => {
                return Some(
                    rest.strip_prefix('"')
                        .and_then(|it| it.strip_suffix('"'))
                        .filter(|it| !it.is_empty())
                        .unwrap_or(rest),
                );
            }
            "/d" | "/s" | "/q" => {}
            _ => return None,
        }
    }
}

/// The step that began a program.
#[derive(Clone, Debug)]
struct Cause {
    /// Whether its command stands in the program's line, or only the other way round, and its place. The most of it counts.
    fits: (bool, u64),
    step: ItemId,
    /// Without what it printed.
    call: Call,
}

/// By its session and the first program of each command. Nothing: no step says that it began it.
type Causes = HashMap<(Uuid, Proc), Option<Cause>>;

/// The one of these steps that began it, or what was found before.
fn cause(ran: &Ran, was: Option<Cause>, steps: &[Item]) -> Option<Cause> {
    let own = bare(&words_of(&ran.line));
    let one = |it: &Item| {
        let Body::Call(call) = &it.body else { return None };
        let sure = began(ran, call);
        let fits = call.tool == Tool::Run && (sure || own.len() > 3 && bare(&call.target).contains(&own));
        let call = Call { target: call.target.clone(), state: call.state, behind: call.behind, ..Call::default() };
        fits.then_some(Cause { fits: (sure, it.n), step: it.id, call })
    };
    // Of one that changed since then only how it is now counts.
    let was = was.filter(|was| !steps.iter().any(|it| it.id == was.step));
    was.into_iter().chain(steps.iter().filter_map(one)).max_by_key(|it| it.fits)
}

/// The same for a program that nobody has seen yet: as far back as it may stand.
fn sought(w: &Write, ran: &Ran) -> Result<Option<Cause>> {
    let steps = |count| w.newest(ThingId(ran.session), 0, count);
    let few = cause(ran, None, &steps(FEW)?);
    if few.as_ref().is_some_and(|it| it.fits.0) { Ok(few) } else { Ok(cause(ran, None, &steps(STEPS)?)) }
}

/// What began each that runs for a session. `was`: what the last look found, up to the change `seen`. For those only the steps
/// since then are read, or every look would read hundreds of them again.
fn causes(w: &Write, thing: ThingId, all: &[&Ran], was: &Causes, seen: Rev) -> Result<Causes> {
    let old = |it: &Ran| was.get(&(it.session, it.root));
    let new = if all.iter().any(|it| old(it).is_some()) { w.changed(thing, seen)? } else { vec![] };
    let one = |it: &&Ran| {
        let found = old(it).map(|was| cause(it, was.clone(), &new));
        Ok(((it.session, it.root), found.map_or_else(|| sought(w, it), Ok)?))
    };
    all.iter().map(one).collect()
}

/// By what a session may wait for it.
fn waited(job: &Job) -> impl Iterator<Item = uuid::Uuid> + use<> {
    job.call.map(|it| it.0).into_iter().chain(job.terminal.map(|it| it.0))
}

/// A page that answers there says its title.
fn title(port: u16) -> Option<String> {
    let doors = [SocketAddr::from(([127, 0, 0, 1], port)), SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], port))];
    let mut line = doors.iter().find_map(|it| TcpStream::connect_timeout(it, Duration::from_millis(200)).ok())?;
    line.set_read_timeout(Some(Duration::from_millis(700))).ok()?;
    line.write_all(
        format!("GET / HTTP/1.1\r\nHost: localhost:{port}\r\nAccept: text/html\r\nConnection: close\r\n\r\n")
            .as_bytes(),
    )
    .ok()?;
    let mut said = vec![];
    let _ = line.take(64 << 10).read_to_end(&mut said);
    let said = String::from_utf8_lossy(&said);
    let (head, body) = said.split_once("\r\n\r\n")?;
    if !head.to_lowercase().contains("text/html") {
        return None;
    }
    let low = body.to_ascii_lowercase();
    let name = low.find("<title").and_then(|at| {
        let from = at + low[at..].find('>')? + 1;
        Some(words::clip(body.get(from..from + low[from..].find("</title")?)?.trim(), 80))
    });
    Some(name.unwrap_or_default())
}

/// What the store knows about a session that something runs for.
struct Of {
    thing: Thing,
    folder: Option<PathBuf>,
}

impl Host {
    fn jobs(&self) -> MutexGuard<'_, Known> {
        crate::lock(&self.jobs.known)
    }

    pub fn look_at_jobs(&self) {
        self.jobs.look.notify_one();
    }

    /// Something new stands in this terminal: what it says may be that it listens now, or that it began.
    pub fn terminal_shows(&self, terminal: ThingId) {
        if crate::lock(&self.jobs.beside).contains(&terminal) {
            self.jobs.shows.notify_one();
        }
    }

    pub fn all_jobs(&self) -> Vec<Job> {
        self.jobs().jobs.clone()
    }

    /// The programs of all that run, by their numbers.
    pub fn job_programs(&self) -> Vec<(ThingId, JobId, Vec<u32>)> {
        self.jobs()
            .ran
            .iter()
            .map(|(id, it)| (ThingId(it.session), *id, it.all.iter().map(|it| it.id).collect()))
            .collect()
    }

    /// Those that run, each with its programs.
    pub fn jobs_that_run(&self) -> Vec<(Job, Ran)> {
        let known = self.jobs();
        let runs = known.jobs.iter().filter(|it| it.state == JobState::Runs);
        runs.filter_map(|it| Some((it.clone(), known.ran.get(&it.id)?.clone()))).collect()
    }

    /// The windows hear it when this says that something is different.
    pub fn change_jobs(&self, change: impl FnOnce(&mut Vec<Job>, &HashMap<JobId, Ran>) -> bool) {
        let known = &mut *self.jobs();
        if change(&mut known.jobs, &known.ran) {
            self.say_jobs(known);
        }
    }

    pub fn has_job(&self, thing: ThingId, job: JobId) -> bool {
        self.jobs().jobs.iter().any(|it| (it.thing, it.id) == (thing, job))
            || job == JobId(thing.0) && self.terminals.shells().iter().any(|it| it.thing == thing)
    }

    /// Whether the last look found something that runs for this session.
    pub fn has_jobs(&self, thing: ThingId) -> bool {
        self.jobs().jobs.iter().any(|it| it.thing == thing && it.state == JobState::Runs)
    }

    /// Whether something of this session goes on now, also when nobody told of it, or when the system does not say. What a
    /// program keeps for itself does not count.
    pub async fn goes_on(self: &Arc<Self>, thing: ThingId) -> bool {
        let host = self.clone();
        let looks = move || {
            // What cannot be read may be a command.
            let is = |it: &Ran| !it.near || host.write(Keep::Soon, |w| sought(w, it)).map_or(true, |it| it.is_some());
            let look = runs::Look::now();
            !look.is_whole() || runs::all_in(&look).iter().any(|it| it.session == thing.0 && is(it))
        };
        spawn_blocking(looks).await.unwrap_or(true)
    }

    /// What would stop with this session, looked at now.
    pub async fn left_by(self: &Arc<Self>, thing: ThingId) -> Vec<Job> {
        self.look_now().await;
        let whose = self.write(Keep::Soon, |w| with_helpers(w, thing)).unwrap_or_default();
        self.jobs().jobs.iter().filter(|it| it.state == JobState::Runs && whose.contains(&it.thing)).cloned().collect()
    }

    /// Ends what runs in these terminals, looked at now.
    pub async fn stops_in(self: &Arc<Self>, terminals: &[ThingId]) -> Vec<Job> {
        self.look_now().await;
        let there = |it: &&Job| it.state == JobState::Runs && it.terminal.is_some_and(|it| terminals.contains(&it));
        let ids: Vec<_> = self.jobs().jobs.iter().filter(there).map(|it| it.id).collect();
        self.stops(ids, false).await
    }

    async fn look_now(self: &Arc<Self>) {
        // Whoever asked has what the look before found.
        let _ = self.looks_now().await;
    }

    /// Whether something is not as at the last look, or was too young to be told.
    async fn looks_now(self: &Arc<Self>) -> std::result::Result<bool, tokio::task::JoinError> {
        let _one = self.jobs.looking.lock().await;
        let host = self.clone();
        spawn_blocking(move || host.sees_jobs()).await
    }

    /// All programs of this computer, as they were a moment ago. There is one look for everybody.
    pub async fn programs_seen(self: &Arc<Self>) -> Option<Arc<runs::Look>> {
        let _one = self.jobs.looking.lock().await;
        let seen = || crate::lock(&self.jobs.seen).clone();
        if let Some((_, look)) = seen().filter(|it| it.0.elapsed() < LOOKS) {
            return Some(look);
        }
        let host = self.clone();
        spawn_blocking(move || host.sees_jobs()).await.ok()?;
        seen().map(|it| it.1)
    }

    /// For the next engine, should this one be killed.
    #[cfg(windows)]
    fn writes_down_left(&self) {
        let (now, mut was) = (runs::beside(), crate::lock(&self.jobs.left));
        // A copy of the folder is not this one.
        let said = serde_json::json!([self.folder, now]).to_string();
        if *was != now && std::fs::write(self.folder.join(crate::LEFT), said).is_ok() {
            *was = now;
        }
    }

    /// Everything that runs for sessions now, and what the person stopped. The windows hear it when it is not as before.
    fn sees_jobs(self: &Arc<Self>) -> bool {
        #[cfg(feature = "pretend")]
        LOOKED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let shells = self.terminals.shells();
        let look = Arc::new(runs::Look::now());
        *crate::lock(&self.jobs.seen) = Some((Instant::now(), look.clone()));
        let mut all: Vec<(Ran, Option<ThingId>)> = runs::all_in(&look).into_iter().map(|it| (it, None)).collect();
        #[cfg(windows)]
        self.writes_down_left();
        let owners = self.write(Keep::Soon, |w| {
            let mut found = vec![];
            for it in &shells {
                let Some(thing) = w.thing(it.thing)? else { continue };
                if let Some(owner) = thing.with.or(thing.from).filter(|owner| *owner != thing.id) {
                    found.push((it.clone(), owner));
                }
            }
            Ok(found)
        });
        let owners = owners.unwrap_or_default();
        *crate::lock(&self.jobs.beside) = owners.iter().map(|(it, _)| it.thing).collect();
        for (Shell { thing, program, plain }, owner) in owners {
            all.extend(runs::within(&look, owner.0, program, !plain).map(|it| (it, Some(thing))));
        }
        let sessions: HashSet<ThingId> = all.iter().map(|it| ThingId(it.0.session)).collect();
        let (mut of, mut gone, mut why) = (HashMap::new(), HashSet::new(), Causes::new());
        let (was, seen) = {
            let known = &mut *self.jobs();
            (std::mem::take(&mut known.causes), known.seen)
        };
        let read = self.write(Keep::Soon, |w| {
            for id in &sessions {
                // One that this engine never had belongs to another.
                let thing = match w.row(id.0)? {
                    // A command in a terminal is told of by its terminal.
                    Some(Row::Thing(thing)) if matches!(thing.kind, Kind::Terminal { .. }) => continue,
                    Some(Row::Thing(thing)) => thing,
                    Some(Row::Gone(Gone::Thing(_))) => {
                        gone.insert(*id);
                        continue;
                    }
                    _ => continue,
                };
                let its: Vec<&Ran> = all.iter().map(|it| &it.0).filter(|it| it.session == id.0).collect();
                why.extend(causes(w, *id, &its, &was, seen)?);
                let folder = crate::tools::works_in(self, w, &thing).ok();
                of.insert(*id, Of { thing, folder });
            }
            // One that is stopped stays until its session is gone.
            let mut kept = vec![];
            for (id, job) in w.all_kept::<Job>(STOPPED)? {
                if w.thing(job.thing)?.is_some() { kept.push(job) } else { w.keep::<Job>(STOPPED, id, None)? }
            }
            Ok((kept, w.rev()))
        });
        let Ok((kept, seen)) = read else {
            // Nobody knows now whose command is whose.
            self.jobs.pauses.lets_go();
            return true;
        };
        // Whose session was deleted while they ran.
        // On Windows that ended with its program, and what goes on there may be the person's.
        let of_gone = |it: &&(Ran, _)| cfg!(unix) && gone.contains(&ThingId(it.0.session));
        all.iter().filter(of_gone).for_each(|it| _ = runs::stop(&it.0));
        // Not what the person started in a terminal, and nothing of another Nova.
        let ours = all.iter().filter(|it| it.1.is_none() && of.contains_key(&ThingId(it.0.session)));
        let short = self.is_short();
        self.jobs.pauses.look(short, || {
            let next = self.jobs.look.clone();
            Asked {
                short,
                look: look.clone(),
                all: ours.map(|it| it.0.clone()).collect(),
                at: nova_store::now(),
                folder: nova_terminal::pty::folder,
                tells: Box::new(move || next.notify_one()),
            }
        });

        let now = nova_store::now();
        let known = &mut *self.jobs();
        if !std::mem::replace(&mut known.read, true) {
            known.jobs.clone_from(&kept);
        }
        // Nothing could end these. They run on, and whoever waits for them waits.
        let stay: Vec<_> = known.ends.iter().filter(|(_, it)| it.0 <= Instant::now()).map(|(id, _)| *id).collect();
        known.ends.retain(|id, _| !stay.contains(id));
        let mut jobs: Vec<Job> = vec![];
        let mut ran = HashMap::new();
        let mut young = false;
        for (it, terminal) in all {
            let thing = ThingId(it.session);
            let Some(of) = of.get(&thing) else { continue };
            // Its first program may have ended, and the others go on.
            let same = |old: &Ran| {
                old.session == it.session
                    && (old.root == it.root
                        || old.root.group == it.root.group && old.all.iter().any(|p| it.all.contains(p)))
            };
            let old = known.ran.iter().find(|(_, old)| same(old));
            let old = old.and_then(|(id, _)| known.jobs.iter().find(|job| job.id == *id));
            let cause = why.get(&(it.session, it.root)).and_then(Option::as_ref);
            if old.is_none() && terminal.is_none() {
                // In front of a turn it is a step of that turn, and what a program keeps for itself is no command.
                let in_front = of.thing.busy()
                    && cause.is_some_and(|it| it.call.state == CallState::Running && !it.call.behind)
                    && it.near;
                let told = cause.is_some_and(|it| it.call.state == CallState::Running && it.call.behind);
                let early = now - it.root.born < YOUNG && it.ports.is_empty();
                let turns = of.thing.busy() && it.ports.is_empty() && !told;
                if in_front || early || turns || it.near && cause.is_none() {
                    young |= early;
                    continue;
                }
            }
            let told = cause.filter(|it| it.call.behind && it.fits.0);
            let words = told.map_or_else(|| words_of(&it.line), |it| it.call.target.clone());
            // The same one again, by whoever started it.
            let again = |job: &&Job| {
                job.thing == thing
                    && !jobs.iter().any(|it| it.id == job.id)
                    && !ran.contains_key(&job.id)
                    && (job.terminal.is_some() && job.terminal == terminal
                        || job.state == JobState::Stopped && bare(&job.words) == bare(&words))
            };
            let old = old.or_else(|| known.jobs.iter().find(again)).cloned();
            let server = !it.ports.is_empty() || old.as_ref().is_some_and(|it| it.kind == JobKind::Server);
            let folder = nova_terminal::pty::folder(it.root.id).or_else(|| of.folder.clone());
            let id = old.as_ref().map_or_else(JobId::new, |it| it.id);
            let page = |port: u16| known.pages.get(&(id, port)).and_then(|it| it.0.clone());
            let stopping = known.ends.contains_key(&id);
            jobs.push(Job {
                id,
                thing,
                kind: if server { JobKind::Server } else { JobKind::Command },
                words: old.as_ref().map(|it| it.words.clone()).filter(|it| !it.is_empty()).unwrap_or(words),
                folder: folder.map(|it| it.display().to_string()).unwrap_or_default(),
                call: old.as_ref().and_then(|it| it.call).or(cause.map(|it| it.step)),
                terminal,
                ports: it.ports.iter().map(|port| Port { port: *port, page: page(*port) }).collect(),
                since: if it.root.born > 0 { it.root.born } else { old.as_ref().map_or(now, |it| it.since) },
                state: if stopping { JobState::Stopping } else { JobState::Runs },
                settled: false,
                // Started again it is another one.
                idle: old.as_ref().filter(|it| it.state != JobState::Stopped).and_then(|it| it.idle),
            });
            ran.insert(id, it);
        }
        known.starts.retain(|_, until| *until > Instant::now());
        for old in &known.jobs {
            let starts = known.starts.contains_key(&old.id);
            if let Some((_, settled)) = known.ends.get(&old.id).filter(|_| !ran.contains_key(&old.id)) {
                if self.there(&old.thing) {
                    jobs.push(Job { state: JobState::Stopped, settled: *settled, ..old.clone() });
                }
            } else if !ran.contains_key(&old.id)
                && (matches!(old.state, JobState::Stopped | JobState::Stopping) || starts)
                && self.there(&old.thing)
            {
                jobs.push(old.clone());
            }
        }
        known.starts.retain(|id, _| !ran.contains_key(id));
        known.ends.retain(|id, _| ran.contains_key(id));
        jobs.sort_by_key(|it| (it.since, it.id));
        let over: Vec<JobId> =
            kept.iter().map(|it| it.id).filter(|id| ran.contains_key(id) && !known.ends.contains_key(id)).collect();
        known.pages.retain(|(id, _), _| jobs.iter().any(|it| it.id == *id));
        (known.causes, known.seen) = (why, seen);
        let news = known.jobs != jobs;
        // Also one that only started another, which ends by itself.
        let moved = news || young || known.ran.iter().any(|(id, it)| ran.get(id).is_none_or(|now| now.all != it.all));
        (known.jobs, known.ran) = (jobs, ran);
        let ask: Vec<(JobId, u16)> = known
            .jobs
            .iter()
            .filter(|it| it.state == JobState::Runs)
            .flat_map(|it| it.ports.iter().map(|port| (it.id, port.port)))
            .collect();
        let ask: Vec<_> = ask
            .into_iter()
            .filter(|it| known.pages.get(it).is_none_or(|(page, times)| page.is_none() && *times < 5))
            .collect();
        let stay: Vec<_> = known.jobs.iter().filter(|it| stay.contains(&it.id)).flat_map(waited).collect();
        if !stay.is_empty() {
            let _ = self.write(Keep::Soon, |w| stay.iter().try_for_each(|id| crate::commands::stop(w, *id, false)));
        }
        if !over.is_empty() {
            let _ = self.write(Keep::Soon, |w| over.iter().try_for_each(|id| w.keep::<Job>(STOPPED, id.0, None)));
        }
        if news {
            let servers = known.jobs.iter().filter(|job| job.kind == JobKind::Server);
            let _ = self.write(Keep::Disk, |w| {
                for job in servers {
                    if let Some(id) = job.terminal.map(|it| it.0).or_else(|| job.call.map(|it| it.0)) {
                        crate::commands::server(w, id)?;
                    }
                }
                Ok(())
            });
            self.say_jobs(known);
        }
        if !ask.is_empty() {
            self.ask_pages(ask);
        }
        moved
    }

    fn there(self: &Arc<Self>, thing: &ThingId) -> bool {
        self.write(Keep::Soon, |w| w.thing(*thing)).is_ok_and(|it| it.is_some())
    }

    /// Beside the look, because a server may take its time.
    fn ask_pages(self: &Arc<Self>, ask: Vec<(JobId, u16)>) {
        let host = self.clone();
        std::thread::spawn(move || {
            for (id, port) in ask {
                let page = title(port);
                let known = &mut *host.jobs();
                let old = known.pages.entry((id, port)).or_default();
                *old = (page.clone(), old.1.saturating_add(1));
                let there = known
                    .jobs
                    .iter_mut()
                    .find(|it| it.id == id)
                    .and_then(|it| it.ports.iter_mut().find(|it| it.port == port));
                if let Some(there) = there.filter(|it| it.page != page) {
                    there.page = page;
                    host.say_jobs(known);
                }
            }
        });
    }

    fn say_jobs(&self, known: &Known) {
        self.core().send(&Down::Jobs(known.jobs.clone()), |w| w.watches && w.guest.is_none());
    }

    /// Whether this one began after what the person saw. The clock of a computer can be put right by a moment meanwhile.
    pub fn began_since(&self, job: JobId, seen: Ms) -> bool {
        self.jobs().jobs.iter().any(|it| it.id == job && it.state == JobState::Runs && it.since > seen + MOMENT)
    }

    /// The press on Stop, or on Start again.
    pub fn job(self: &Arc<Self>, job: JobId, on: bool) {
        let host = self.clone();
        self.spawn(
            async move { if on { host.starts(vec![job]).await } else { drop(host.stops(vec![job], false).await) } },
        );
    }

    /// Ends these, each with all that it started, and gives what they were. One that takes too long is in `ends` then.
    async fn stops(self: &Arc<Self>, ids: Vec<JobId>, settled: bool) -> Vec<Job> {
        let _one = self.jobs.looking.lock().await;
        let mut work = tokio::task::JoinSet::new();
        {
            let known = &mut *self.jobs();
            // Written down first: they can be gone before this engine hears of it, and it can be gone, too.
            let ends = known.jobs.iter().filter(|it| ids.contains(&it.id) && it.state == JobState::Runs);
            let ends: Vec<_> = ends.map(|it| Job { state: JobState::Stopped, settled, ..it.clone() }).collect();
            if self
                .write(Keep::Disk, |w| {
                    ends.iter().try_for_each(|it| {
                        for id in waited(it) {
                            crate::commands::stop(w, id, true)?;
                        }
                        w.keep(STOPPED, it.id.0, Some(it))
                    })
                })
                .is_err()
                && !settled
            {
                // Settling already cancelled its waits in the person's write.
                return vec![];
            }
            for id in ids {
                let (Some(job), Some(ran)) =
                    (known.jobs.iter_mut().find(|it| it.id == id && it.state == JobState::Runs), known.ran.get(&id))
                else {
                    continue;
                };
                let (was, ran) = (job.clone(), ran.clone());
                job.state = JobState::Stopping;
                if let Some(terminal) = job.terminal {
                    self.terminal_stops(terminal);
                }
                #[cfg(feature = "pretend")]
                if self.folder.join("slow-end").exists() {
                    // As on a busy computer: it ends only after the patience for it did, here when a test says so.
                    let holds = self.folder.join("slow-end");
                    work.spawn_blocking(move || {
                        std::thread::spawn(move || {
                            while holds.exists() {
                                std::thread::sleep(Duration::from_millis(10));
                            }
                            runs::stop(&ran)
                        });
                        (false, was)
                    });
                    continue;
                }
                work.spawn_blocking(move || (runs::stop(&ran), was));
            }
            self.say_jobs(known);
        }
        let mut told = vec![];
        while let Some(it) = work.join_next().await {
            let Ok((over, was)) = it else { continue };
            if over {
                let _ = self.write(Keep::Disk, |w| waited(&was).try_for_each(|id| crate::commands::ended(w, id)));
            }
            let known = &mut *self.jobs();
            if let Some(job) = known.jobs.iter_mut().find(|it| it.id == was.id) {
                if over {
                    (job.state, job.settled) = (JobState::Stopped, settled);
                    known.ran.remove(&was.id);
                } else {
                    // The looks see when it is gone, or that nothing could end it.
                    known.ends.insert(was.id, (Instant::now() + ENDS, settled));
                }
                told.push(was);
            }
            self.say_jobs(known);
        }
        told.sort_by_key(|it| (it.since, it.id));
        told
    }

    /// The same commands in the same folders, each in a terminal that belongs to the session.
    async fn starts(self: &Arc<Self>, ids: Vec<JobId>) {
        let one = self.jobs.looking.lock().await;
        for id in ids {
            let Some(mut job) =
                self.jobs().jobs.iter().find(|it| it.id == id && it.state == JobState::Stopped).cloned()
            else {
                continue;
            };
            let made = self.write(Keep::Disk, |w| {
                let Some(owner) = w.thing(job.thing)? else { return Ok(None) };
                let old = job
                    .terminal
                    .map_or(Ok(None), |it| w.thing(it))?
                    .filter(|it| matches!(it.kind, Kind::Terminal { .. }));
                let new = old.is_none();
                let terminal = old.unwrap_or_else(|| {
                    let kind = Kind::Terminal { shell: Some(by_shell(&job.words)) };
                    let name = words::clip(&job.words, 60);
                    Thing {
                        from: Some(owner.id),
                        with: Some(owner.id),
                        ..Thing::new(ThingId::new(), owner.workspace, kind, name, w.now)
                    }
                });
                let id = terminal.id;
                w.put_thing(Thing { settled: false, ..terminal })?;
                w.keep::<Job>(STOPPED, job.id.0, None)?;
                Ok(Some((id, new)))
            });
            let Ok(Some((terminal, new))) = made else { continue };
            (job.terminal, job.state, job.settled, job.idle) = (Some(terminal), JobState::Runs, false, None);
            job.since = nova_store::now();
            // It listens nowhere yet.
            job.ports.clear();
            {
                let known = &mut *self.jobs();
                known.starts.insert(id, Instant::now() + STARTS);
                known.jobs.iter_mut().filter(|it| it.id == id).for_each(|it| it.clone_from(&job));
                self.say_jobs(known);
            }
            self.terminal_starts(terminal, new.then(|| PathBuf::from(&job.folder)), &job.words);
        }
        drop(one);
        self.look_at_jobs();
    }

    /// Sessions that were put away and rest now stop what they left, and those that came back start it again.
    async fn settles(self: &Arc<Self>) {
        let ending: HashSet<ThingId> = self.jobs().left.keys().copied().collect();
        let todo = self.write(Keep::Soon, |w| {
            let (mut away, mut back) = (vec![], vec![]);
            for (id, _) in w.all_kept::<bool>(STOPS)? {
                let thing = ThingId(id);
                if ending.contains(&thing) {
                    continue;
                }
                // Whoever said something there meanwhile wants it to go on.
                if w.thing(thing)?.is_none_or(|it| !it.settled) {
                    w.keep::<bool>(STOPS, id, None)?;
                    continue;
                }
                let all = with_helpers(w, thing)?;
                let mut works = false;
                for it in &all {
                    works |= w.thing(*it)?.is_some_and(|it| matches!(it.mark, nova_model::Mark::Working { .. }))
                        || w.at_work_for(*it)? > 0;
                }
                if !works {
                    away.push((thing, all));
                }
            }
            for (id, _) in w.all_kept::<bool>(RESUMES)? {
                // They left again before it started: then it only has to be told.
                if w.kept::<bool>(STOPS, id)?.is_none() {
                    back.push(ThingId(id));
                }
            }
            Ok((away, back))
        });
        let Ok((away, back)) = todo else { return };
        self.decides();
        if away.is_empty() && back.is_empty() {
            return;
        }
        self.look_now().await;
        #[cfg(feature = "pretend")]
        if self.folder.join("slow-look").exists() {
            // As on a computer where very much runs, here until a test says so.
            let _ = std::fs::write(self.folder.join("looks"), "");
            while self.folder.join("slow-look").exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        for (thing, all) in away {
            // The look took a moment, and whoever said something there meanwhile wants it to go on.
            if !self.write(Keep::Soon, |w| goes_away(w, thing)).unwrap_or(false) {
                continue;
            }
            let (ids, mut told) = {
                let known = self.jobs();
                let its = |it: &&Job| all.contains(&it.thing);
                // One that is only starting cannot be stopped yet. The next look finds it, or that it never came.
                if known.jobs.iter().filter(its).any(|it| known.starts.contains_key(&it.id)) {
                    continue;
                }
                let runs = known.jobs.iter().filter(its).filter(|it| it.state == JobState::Runs);
                // Nobody pressed the Stop of one that Nova only names.
                let sure = |it: &&Job| known.ran.get(&it.id).is_none_or(|it| it.sure);
                let ids: Vec<JobId> = runs.filter(sure).map(|it| it.id).collect();
                let owes = self.write(Keep::Soon, |w| w.kept::<bool>(RESUMES, thing.0));
                let owes = matches!(owes, Ok(Some(false)));
                let over = |it: &&Job| owes && it.settled && it.state == JobState::Stopped;
                (ids, known.jobs.iter().filter(its).filter(over).cloned().collect::<Vec<_>>())
            };
            // First the agent's program, which would wake and ask its model why its server is gone.
            for it in &all {
                let worker = self.core().workers.get(it).cloned();
                if let Some(worker) = worker {
                    let (done, wait) = tokio::sync::oneshot::channel();
                    if worker.send(Order::Settles(done)).is_ok() {
                        let _ = timeout(Duration::from_secs(1), wait).await;
                    }
                }
            }
            if !ids.is_empty() {
                told.extend(self.stops(ids, true).await);
            }
            self.jobs().left.insert(thing, told);
        }
        self.decides();
        for thing in back {
            let whose = self.write(Keep::Soon, |w| with_helpers(w, thing)).unwrap_or_default();
            // What is still on its way out starts when it is gone.
            let waits = |known: &Known| {
                known.jobs.iter().any(|it| known.ends.contains_key(&it.id) && whose.contains(&it.thing))
            };
            if waits(&self.jobs()) {
                continue;
            }
            self.jobs().left.remove(&thing);
            let _ = self.write(Keep::Disk, |w| w.keep::<bool>(RESUMES, thing.0, None));
            let ids =
                self.jobs().jobs.iter().filter(|it| it.settled && whose.contains(&it.thing)).map(|it| it.id).collect();
            self.starts(ids).await;
        }
    }

    /// Of each session whose last program is gone: whether they came back meanwhile, else what is told of it.
    fn decides(self: &Arc<Self>) {
        let gone: Vec<(ThingId, Vec<Job>)> = {
            let known = &mut *self.jobs();
            let ends = &known.ends;
            let mut gone: Vec<_> =
                known.left.extract_if(|_, told| told.iter().all(|it| !ends.contains_key(&it.id))).collect();
            // What nothing could end was not stopped.
            let over = |it: &Job| known.jobs.iter().any(|now| now.id == it.id && now.state == JobState::Stopped);
            gone.iter_mut().for_each(|(_, told)| told.retain(over));
            gone
        };
        for (thing, over) in gone {
            let _ = self.write(Keep::Disk, |w| {
                // Undo was pressed, and has its own mark.
                if w.kept::<bool>(STOPS, thing.0)?.is_none() {
                    return Ok(());
                }
                w.keep::<bool>(STOPS, thing.0, None)?;
                // They came back while it stopped: it starts again.
                if !over.is_empty() && w.thing(thing)?.is_some_and(|it| !it.settled) {
                    self.look_at_jobs();
                    return w.keep(RESUMES, thing.0, Some(&false));
                }
                w.keep::<bool>(RESUMES, thing.0, None)?;
                match stopped(&over) {
                    Some(words) => {
                        did(w, &self.me(w, thing)?, What::Stopped, None, words.trim_start_matches("Stopped "))
                    }
                    None => Ok(()),
                }
            });
        }
    }

    /// Whether a session that was put away or brought back still waits for what it left.
    fn owes(self: &Arc<Self>) -> bool {
        let waits =
            |w: &mut Write| Ok(!w.all_kept::<bool>(STOPS)?.is_empty() || !w.all_kept::<bool>(RESUMES)?.is_empty());
        self.write(Keep::Soon, waits).unwrap_or(false)
    }

    /// How many compilers of agents wait until there is memory for them again.
    pub fn builds_that_wait(&self) -> u32 {
        self.jobs.pauses.waits()
    }

    /// How long until the next look when nothing happens before, at least how long after a terminal showed something, and all
    /// whose end it has to know of. `since`: how long nothing happened.
    fn pause(self: &Arc<Self>, since: Duration) -> (Duration, Duration, Vec<Proc>) {
        let (moves, all) = {
            let known = self.jobs();
            let all: Vec<Proc> = known.ran.values().flat_map(|it| it.all.iter().copied()).collect();
            (!known.ends.is_empty() || !known.starts.is_empty(), all)
        };
        let owes = self.owes();
        let (here, works) = {
            let core = self.core();
            (core.has_window(), !core.works.all.is_empty())
        };
        let often = if here { LOOKS } else { SELDOM };
        let pause = if moves {
            SOON
        } else if owes || works {
            often
        } else if since > COMES && all.is_empty() && !runs::some() && self.terminals.shells().is_empty() {
            RESTS
        } else {
            (since / PART).clamp(often, RESTS)
        };
        // Memory runs full in seconds, also while nobody has a window open.
        let pause = if self.builds_that_wait() > 0 || works && self.is_short() { pause.min(LOOKS) } else { pause };
        (pause, pause.min(often), all)
    }
}

/// Looks when something may have changed, and seldom else.
pub async fn keep(host: Arc<Host>) {
    // What the programs before started ends with them.
    host.those_before_are_gone().await;
    let mut since = Instant::now();
    // The last look was for what a terminal showed.
    let mut shown = false;
    let began = host.core().works.began.clone();
    loop {
        host.settles().await;
        host.feels();
        let moved = loops::joined(host.looks_now().await).unwrap_or(true);
        loops::point(&host, "background-commands");
        host.watches().await;
        let looked = Instant::now();
        if moved {
            since = looked;
        }
        let (mut pause, least, all) = host.pause(since.elapsed());
        let ended = ends::first(&all);
        if ended.is_none() {
            pause = pause.min(SELDOM);
        }
        // A shell shows what was typed before it starts anything, and what that starts may say nothing.
        if std::mem::take(&mut shown) {
            pause = pause.min(least);
        }
        // A build starts one program after the other, and one of them has always just ended.
        let soon = if since.elapsed() > COMES { least.min(SOON) } else { least };
        let ended = async {
            match ended {
                Some(it) => it.await,
                None => std::future::pending().await,
            }
            // Those that go with it, and never one look after the other.
            sleep_until(looked + soon).await;
        };
        // What it shows all the time is no reason to look more often than with somebody at work.
        let shows = async {
            host.jobs.shows.notified().await;
            sleep_until(looked + least).await;
        };
        tokio::select! {
            () = host.jobs.look.notified() => since = Instant::now(),
            () = began.notified() => since = Instant::now(),
            () = ended => since = Instant::now(),
            () = shows => shown = true,
            () = sleep(pause) => {}
        }
    }
}

/// Its program ends because the session was put away: nobody has to be told, and what it left counts as stopped.
pub fn put_away(w: &mut Write, thing: ThingId) -> Result<()> {
    let _ = inside::cut(w, thing, |call| call.behind);
    w.set_left(thing, false)?;
    w.change_thing(thing, |it| it.background = None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_model::WorkspaceId;
    use nova_store::Store;

    fn line(words: &[&str]) -> Vec<String> {
        words.iter().map(|it| (*it).into()).collect()
    }

    fn ran(words: &[&str]) -> Ran {
        Ran { line: line(words), ..Ran::of(Proc { id: 2, parent: 1, group: 2, born: 0 }) }
    }

    fn runs(target: &str, out: &str) -> Body {
        Body::Call(Call { tool: Tool::Run, target: target.into(), out: out.into(), ..Call::default() })
    }

    /// Every two seconds it read the last 400 steps of each session for which something runs, with all that their commands had
    /// printed. After a long day that was half of what the engine did, and nobody could write meanwhile.
    #[test]
    fn a_look_reads_only_what_is_new_and_knows_what_began_a_program_long_ago() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
        let thing = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Room, "One".into(), 0);
        let serves = Ran { session: thing.id.0, ..ran(&["npm", "run", "dev"]) };
        let looks = |store: &mut Store, was: &Causes, seen| {
            let at = Instant::now();
            let look = |w: &mut Write| Ok((causes(w, thing.id, &[&serves], was, seen)?, w.rev()));
            let ((all, seen), _) = store.write(Keep::Soon, look).unwrap();
            let found = all[&(thing.id.0, serves.root)].as_ref().map(|it| (it.step, it.call.state));
            (found, all, seen, at.elapsed())
        };
        let add = |w: &mut Write, body| Ok(w.add(thing.id, ItemId::new(), None, body)?.id);
        let begins = |w: &mut Write| {
            w.put_thing(thing.clone())?;
            add(w, runs("npm run dev &", ""))
        };
        let first = store.write(Keep::Soon, begins).unwrap().0;
        let (found, was, seen, _) = looks(&mut store, &Causes::new(), 0);
        assert_eq!(found, Some((first, CallState::Running)));

        let long = "A line that it printed.\n".repeat(300);
        let works = |w: &mut Write| (0..STEPS).try_for_each(|n| add(w, runs(&format!("ls {n}"), &long)).map(drop));
        store.write(Keep::Soon, works).unwrap();
        let (found, was, seen, _) = looks(&mut store, &was, seen);
        assert_eq!(found, Some((first, CallState::Running)), "hundreds of steps came after it");
        let (found, _, _, all) = looks(&mut store, &Causes::new(), 0);
        assert_eq!(found, None, "so far back nobody looks for the first time");
        let again = (0..5).map(|_| looks(&mut store, &was, seen).3).min().unwrap();
        assert!(again * 5 < all, "{again:?} when nothing is new, and {all:?} for all of it");

        let ends = |w: &mut Write| {
            let mut it = w.item(first)?.unwrap();
            if let Body::Call(call) = &mut it.body {
                call.state = CallState::Done;
            }
            w.put_item(it)
        };
        store.write(Keep::Soon, ends).unwrap();
        let (found, was, seen, _) = looks(&mut store, &was, seen);
        assert_eq!(found, Some((first, CallState::Done)));
        let second = store.write(Keep::Soon, |w| add(w, runs("npm run dev &", ""))).unwrap().0;
        assert_eq!(looks(&mut store, &was, seen).0, Some((second, CallState::Running)));
    }

    #[test]
    fn a_command_is_known_again_whatever_quotes_a_program_put_around_it() {
        let step = |n, target: &str| {
            let (id, thing, body) = (ItemId::new(), ThingId::new(), runs(target, ""));
            Item { id, thing, n, rev: 0, at: 0, run: None, stands: None, body }
        };
        let steps = [step(3, "ls"), step(2, "PORT=1 npm run dev -- --name 'my shop'"), step(1, "npm run watch &")];
        let of = |ran: &Ran| cause(ran, None, &steps).map(|it| it.step);
        let shell =
            ran(&["/bin/zsh", "-c", "source x && eval 'PORT=1 npm run dev -- --name '\\''my shop'\\''' < /dev/null"]);
        assert_eq!(of(&shell), Some(steps[1].id));
        assert_eq!(of(&ran(&["npm", "run", "watch"])), Some(steps[2].id), "its shell is gone");
        assert_eq!(of(&ran(&["node", "mcp-server.js"])), None);
        let cmd = ran(&[r#""cmd" /c "npm run watch & rem""#]);
        let told = cause(&cmd, None, &[step(2, "ls"), step(1, "npm run watch & rem &")]);
        assert_eq!(told.map(|it| it.call.target).as_deref(), Some("npm run watch & rem &"));
        assert_eq!(words_of(&line(&["/bin/sh", "-lc", "a && b"])), "a && b");
        assert_eq!(words_of(&line(&[r#"C:\Windows\system32\cmd.exe /d /s /c "npm run dev""#])), "npm run dev");
        assert_eq!(
            words_of(&line(&[r#""C:\Program Files\nodejs\node.exe" /c x.js"#])),
            r#""C:\Program Files\nodejs\node.exe" /c x.js"#
        );
        assert_eq!(words_of(&line(&["node", "my file.js", "it's"])), "node 'my file.js' 'it'\\''s'");
    }
}
