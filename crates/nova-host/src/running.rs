//! What runs on this computer and belongs to no session: servers that the person started, in a terminal of Nova or outside of
//! it, and commands in terminals of their own. It is looked for only when a window asks, and nothing is started or opened.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc::channel};
use std::time::{Duration, Instant};

use nova_agents::runs::{self, Look, Proc};
use nova_model::{Port, Running, ThingId, Workspace};
use nova_store::Keep;

use crate::{Host, holds, site};

/// So long a server has for its title. What comes later stands there with the next look.
const SOON: Duration = Duration::from_millis(500);
/// The system gives ports from here on to whoever does not care which: what listens there and shows no page is for programs.
const ANY: u16 = 49_152;
/// They listen in many a project, and nobody opens one with a press.
const STORES: [&str; 12] = [
    "postgres",
    "mysqld",
    "mariadbd",
    "mongod",
    "mongos",
    "redis-server",
    "valkey-server",
    "memcached",
    "sqlservr",
    "etcd",
    "clickhouse",
    "influxd",
];
/// These do nothing but show pages, so one of them is meant wherever it runs.
const SHOWS: [&str; 8] = ["hugo", "caddy", "zola", "trunk", "mdbook", "mkdocs", "jekyll", "http-server"];

/// The title at each port of a program, asked once as long as that program lives. Nothing: it shows no page, or has not said
/// it yet.
pub type Titles = HashMap<(u16, u32, i64), Option<String>>;

/// The name of a program without its folder and its ending.
fn named(file: &str) -> String {
    Path::new(file).file_stem().map(|it| it.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// The folders of the projects, where they really are, as a program says it of itself. On Windows as they are written, as they
/// stand in its line. One that holds the person's whole home would make everything a project.
fn projects(all: Vec<Workspace>, home: Option<&Path>) -> Vec<PathBuf> {
    let real = |it: PathBuf| if cfg!(windows) { it } else { nova_model::files::real(&it).unwrap_or(it) };
    let home = home.map(|it| real(it.into()));
    let folders = all.into_iter().filter(|it| !it.closed).filter_map(|it| it.folder).map(|it| real(it.into()));
    folders.filter(|it| it.is_absolute() && !home.as_ref().is_some_and(|home| home.starts_with(it))).collect()
}

/// Where a program works when that is within a project. Windows says it of no other program: there it is the project that its
/// line names. The line itself goes nowhere.
fn place(id: u32, projects: &[PathBuf]) -> Option<PathBuf> {
    if cfg!(windows) {
        let line = runs::line(id).join(" ").replace('\\', "/").to_lowercase();
        let names = |it: &&PathBuf| {
            let it = it.to_string_lossy().replace('\\', "/").to_lowercase();
            line.contains(&format!("{}/", it.trim_end_matches('/')))
        };
        return projects.iter().filter(names).max_by_key(|it| it.as_os_str().len()).cloned();
    }
    nova_terminal::pty::folder(id).filter(|at| projects.iter().any(|it| at.starts_with(it)))
}

fn called(folder: &Path) -> String {
    folder.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default()
}

/// One that was found, before anybody asked for its title.
struct Found {
    name: String,
    by: Proc,
    port: Option<u16>,
    terminal: Option<ThingId>,
    /// Without a page it is not worth a row.
    shows: bool,
    /// It and all that it started.
    all: Vec<u32>,
}

impl Host {
    pub async fn running(self: &Arc<Self>) -> Vec<Running> {
        let Some(look) = self.programs_seen().await else { return vec![] };
        let host = self.clone();
        tokio::task::spawn_blocking(move || host.running_in(&look)).await.unwrap_or_default()
    }

    /// Takes a moment: not on a thread that others wait for.
    fn running_in(self: &Arc<Self>, look: &Look) -> Vec<Running> {
        let read = self.write(Keep::Soon, |w| {
            let mut free = vec![];
            for it in self.terminals.shells() {
                let Some(thing) = w.thing(it.thing)? else { continue };
                // Those of a session are among its jobs.
                if thing.with.or(thing.from).is_none_or(|owner| owner == thing.id) {
                    free.push(it);
                }
            }
            Ok((free, w.workspaces()?))
        });
        let Ok((shells, spaces)) = read else { return vec![] };
        let mut known: HashSet<u32> = self.job_programs().into_iter().flat_map(|it| it.2).collect();
        known.extend(runs::programs().into_iter().flat_map(|it| it.1));
        let mut found = vec![];
        for it in shells {
            let Some(ran) = runs::within(look, it.thing.0, it.program, !it.plain) else { continue };
            known.extend(ran.all.iter().map(|it| it.id));
            let name = named(&runs::file(ran.root.id).unwrap_or_default());
            found.push(Found {
                name,
                by: ran.root,
                port: ran.ports.first().copied(),
                terminal: Some(it.thing),
                shows: false,
                all: ran.all.iter().map(|it| it.id).collect(),
            });
        }
        let projects = projects(spaces, std::env::home_dir().as_deref());
        found.extend(outside(look, &known, &projects));
        found.sort_by_key(|it| (it.terminal.is_none(), it.by.born, it.by.id));
        let mut ports = HashSet::new();
        found.retain(|it| it.port.is_none_or(|port| ports.insert(port)));
        self.titles_of(&found);
        let weighed = if found.is_empty() { Default::default() } else { self.weighed() };
        let titles = crate::lock(&self.titles);
        let one = |it: Found| {
            let page = it.port.and_then(|port| titles.get(&(port, it.by.id, it.by.born)).cloned().flatten());
            let worth = page.is_some() || !it.shows && it.port.is_none_or(|port| port < ANY);
            let port = it.port.map(|port| Port { port, page });
            let mega = holds::sum(&weighed, &it.all);
            worth.then_some(Running { name: it.name, port, since: it.by.born, terminal: it.terminal, mega })
        };
        found.into_iter().filter_map(one).collect()
    }

    /// What runs in this terminal ends, with all that it started. The shell stays.
    pub fn ends_command(self: &Arc<Self>, terminal: ThingId) {
        let host = self.clone();
        tokio::task::spawn_blocking(move || {
            let it = host.terminals.shells().into_iter().find(|it| it.thing == terminal)?;
            runs::within(&Look::now(), terminal.0, it.program, !it.plain).map(|ran| runs::stop(&ran))
        });
    }

    /// Each is asked once, all at the same time, and nobody waits longer than `SOON`.
    fn titles_of(self: &Arc<Self>, found: &[Found]) {
        let keys: Vec<_> = found.iter().filter_map(|it| Some((it.port?, it.by.id, it.by.born))).collect();
        let new: Vec<_> = {
            let titles = &mut *crate::lock(&self.titles);
            titles.retain(|it, _| keys.contains(it));
            let new: Vec<_> = keys.into_iter().filter(|it| !titles.contains_key(it)).collect();
            titles.extend(new.iter().map(|it| (*it, None)));
            new
        };
        let (says, hears) = channel();
        for key in new {
            let (host, says) = (self.clone(), says.clone());
            std::thread::spawn(move || {
                let title = site::ask(&format!("http://localhost:{}/", key.0), SOON);
                if let Some(it) = crate::lock(&host.titles).get_mut(&key) {
                    *it = title;
                }
                let _ = says.send(());
            });
        }
        drop(says);
        let until = Instant::now() + SOON;
        while hears.recv_timeout(until.saturating_duration_since(Instant::now())).is_ok() {}
    }
}

/// The servers of this person in one of these folders, and those that only ever show pages. The cheap questions come first:
/// most programs are neither, and are asked nothing more.
fn outside(look: &Look, known: &HashSet<u32>, projects: &[PathBuf]) -> Vec<Found> {
    let mut all = vec![];
    for by in look.others(known) {
        // Windows says at once who listens, and which project a program is of only by its whole line. The others say where one
        // works at once, and where it listens only by all that it has open.
        if cfg!(windows) && look.ports(by.id).is_empty() {
            continue;
        }
        let place = place(by.id, projects);
        let Some(file) = runs::file(by.id) else { continue };
        let name = named(&file);
        let shows = SHOWS.contains(&&*name);
        if STORES.contains(&&*name) || place.is_none() && !shows {
            continue;
        }
        let folder = place.or_else(|| nova_terminal::pty::folder(by.id));
        let called = folder.as_deref().map(called).filter(|it| !it.is_empty()).unwrap_or(name);
        let ids = look.whole(by.id);
        let one = |port| Found { name: called.clone(), by, port: Some(port), terminal: None, shows, all: ids.clone() };
        all.extend(look.ports(by.id).into_iter().map(one));
    }
    all
}
