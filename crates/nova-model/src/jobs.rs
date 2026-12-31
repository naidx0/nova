//! What goes on for a session without its turn: a server that its agent started, a long command, or what runs in a terminal
//! that belongs to it. A host keeps the list of it, and says all of it each time something in it is different.

use crate::{ItemId, JobId, Ms, ThingId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    /// It stays the same when the job is started again.
    pub id: JobId,
    /// The session that it belongs to. That one's project is the job's project.
    pub thing: ThingId,
    pub kind: JobKind,
    /// The command, as it was given.
    pub words: String,
    /// Where it was started, by the whole path.
    #[serde(default)]
    pub folder: String,
    /// The call in the talk that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<ItemId>,
    /// The terminal that it runs in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<ThingId>,
    /// Where it listens, the lowest first. Whatever name of this computer it listens on, a port stands here once.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<Port>,
    /// Since when it runs, or ran.
    pub since: Ms,
    #[serde(default)]
    pub state: JobState,
    /// While it is stopped: Nova did that when its session was put away, so the press that brings that back starts it again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub settled: bool,
    /// It holds so many megabytes, runs for long, and nobody asked it for anything. The engine says so once, until somebody
    /// stops it, keeps it or asks it for something.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle: Option<u32>,
}

/// What a job holds now. It is another number at each look, so it is said only to whoever asks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Weight {
    pub job: JobId,
    /// Megabytes of memory, with all that it started. Nothing: the system does not say it.
    pub mega: u32,
    /// When somebody asked it for something last, as far as its engine saw: a line to one of its ports, or work. Before it
    /// was looked at for the first time nobody knows, and then it is that time.
    pub asked: Ms,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Port {
    pub port: u16,
    /// It answers with a page, and this is its title. Empty: that page has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
}

/// What runs on a computer and is no `Job`, because no session began it: a server that somebody started there, or a command in
/// a terminal of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Running {
    /// The folder of its project, by its name, or what runs in the terminal. Never the line it was started with.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<Port>,
    pub since: Ms,
    /// The terminal of Nova that it runs in. `Act::Job` with that one's number, also as the job, ends it. Nothing: it was
    /// started outside of Nova, and Nova does not end it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<ThingId>,
    /// Megabytes of memory, with all that it started. Nothing: nobody knows.
    #[serde(default, skip_serializing_if = "nothing")]
    pub mega: u32,
}

fn nothing(it: &u32) -> bool {
    *it == 0
}

impl Port {
    /// The one address for all names of this computer.
    pub fn address(&self) -> String {
        format!("http://localhost:{}", self.port)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    /// It listens somewhere.
    Server,
    /// Also what an older version makes of a kind that it does not know.
    #[default]
    #[serde(other)]
    Command,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    /// It was told to end, and something of it is still there.
    Stopping,
    /// Somebody stopped it, and it can be started again. One that ended by itself is in the list no more.
    Stopped,
    /// Also what an older version makes of a state that it does not know.
    #[default]
    #[serde(other)]
    Runs,
}

/// "Stopped 2 servers: 4012, 5173", for the line in the talk and what a window shows with Undo. Nothing for nothing.
pub fn stopped(jobs: &[Job]) -> Option<String> {
    let many = |count: usize, name: &str| if count == 1 { format!("1 {name}") } else { format!("{count} {name}s") };
    let servers: Vec<_> = jobs.iter().filter(|it| it.kind == JobKind::Server).collect();
    let ports: Vec<_> = servers.iter().flat_map(|it| it.ports.iter().map(|it| it.port.to_string())).collect();
    let mut all = vec![];
    if jobs.len() > servers.len() {
        all.push(many(jobs.len() - servers.len(), "command"));
    }
    if !servers.is_empty() {
        let ports = if ports.is_empty() { String::new() } else { format!(": {}", ports.join(", ")) };
        all.push(format!("{}{ports}", many(servers.len(), "server")));
    }
    (!all.is_empty()).then(|| format!("Stopped {}", all.join(" and ")))
}
