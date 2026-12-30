//! What runs in the shells of an engine, seen from outside: an engine from before this cannot say it, and must be asked to
//! make room all the same.

use std::path::PathBuf;

/// One shell of an engine.
#[derive(Debug, PartialEq)]
pub struct InShell {
    /// The program that runs in it. None: it waits for the next command.
    pub runs: Option<String>,
    pub folder: Option<PathBuf>,
}

const SHELLS: [&str; 13] =
    ["sh", "bash", "zsh", "fish", "dash", "ksh", "tcsh", "csh", "nu", "elvish", "pwsh", "powershell", "cmd"];

/// The name of a shell that a person types in: one that was given a command runs that.
pub(super) fn waits(line: &str) -> bool {
    let mut words = line.split_whitespace();
    let program = words.next().unwrap_or_default().trim_start_matches('-');
    is_shell(program.rsplit('/').next().unwrap_or_default()) && words.all(|it| it.starts_with('-') && it != "-c")
}

fn is_shell(name: &str) -> bool {
    SHELLS.contains(&name)
}

#[cfg(unix)]
struct Process {
    id: u32,
    parent: u32,
    group: u32,
    /// The group that has the keyboard.
    front: u32,
    terminal: String,
    name: String,
    line: String,
}

/// The shells of the engine with this number. None: the system did not say.
#[cfg(unix)]
pub fn shells(engine: u32) -> Option<Vec<InShell>> {
    let mut ask = std::process::Command::new("ps");
    ask.args(["-axwwo", "pid=,ppid=,pgid=,tpgid=,tty=,ucomm=,args="]).env("LC_ALL", "C");
    let said = nova_first::output(&mut ask).ok().filter(|it| it.status.success())?;
    let said = String::from_utf8_lossy(&said.stdout);
    let all: Vec<_> = said.lines().filter_map(process).collect();
    let ours = all.iter().filter(|it| it.parent == engine && it.id == it.group && !it.terminal.starts_with('?'));
    Some(ours.map(|shell| InShell { runs: runs(shell, &all), folder: super::folder(shell.id) }).collect())
}

#[cfg(unix)]
fn process(line: &str) -> Option<Process> {
    let mut rest = line;
    let mut next = || {
        let from = rest.trim_start();
        let (word, after) = from.split_once(char::is_whitespace).unwrap_or((from, ""));
        rest = after;
        word
    };
    // Without a terminal the last number is 0 here and -1 there.
    let [id, parent, group, front] = [next(), next(), next(), next()].map(|it| it.parse().unwrap_or(0));
    let (terminal, name) = (next().into(), next().into());
    (id > 0).then(|| Process { id, parent, group, front, terminal, name, line: rest.trim().into() })
}

#[cfg(unix)]
fn runs(shell: &Process, all: &[Process]) -> Option<String> {
    let there: Vec<_> = all.iter().filter(|it| it.terminal == shell.terminal && it.id != shell.id).collect();
    if !waits(&shell.line) {
        let inner = there.iter().find(|it| !is_shell(&it.name));
        return Some(inner.map_or(&shell.name, |it| &it.name).clone());
    }
    // A shell gives each command a group of its own. In its own group are only its helpers, and one well-known helper that
    // tells the prompt about git has a group too.
    let prompt = |group| there.iter().any(|it| it.group == group && it.name.starts_with("gitstatusd"));
    let mut jobs = there.iter().filter(|it| it.group != shell.group && !prompt(it.group));
    let front = jobs.clone().find(|it| it.id == shell.front);
    front.or_else(|| jobs.next()).map(|it| it.name.clone())
}

#[cfg(windows)]
pub fn shells(engine: u32) -> Option<Vec<InShell>> {
    let all = nova_first::programs()?;
    let of = |parent: u32| all.iter().filter(move |it| it.1 == parent);
    let ours = of(engine).filter(|it| is_shell(&it.2));
    let runs = |shell: u32| of(shell).find(|it| it.2 != "conhost" && it.2 != "openconsole").map(|it| it.2.clone());
    Some(ours.map(|it| InShell { runs: runs(it.0), folder: None }).collect())
}

#[test]
fn a_shell_that_was_given_a_command_does_not_wait_for_one() {
    for line in ["-zsh", "/bin/sh", "/opt/homebrew/bin/fish -l", "bash --login -i"] {
        assert!(waits(line), "{line}");
    }
    for line in ["sh -c sleep 5", "/bin/sh -c 'npm run dev'", "htop", "bash build.sh", "/usr/bin/node server.js", ""] {
        assert!(!waits(line), "{line}");
    }
}
