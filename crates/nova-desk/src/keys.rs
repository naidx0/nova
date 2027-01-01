//! From keys to commands. This table is the only place that knows them.

use crate::{Side, Strip, words};

/// What a key can ask for. Everything else a person does is a method of the desk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// A new tab on this side of the strip.
    New(Strip),
    /// The same in the half of a split that has the keyboard.
    NewHere,
    /// The tab. What is in it goes on.
    Close,
    /// The last closed tab.
    Reopen,
    Control,
    /// The Inbox beside the session in front, and away again.
    Inbox,
    Settings,
    /// The session that has waited longest for the person, the next one, and at the end back.
    Waiting,
    /// What is used of the plans, and by which model.
    Usage,
    /// Everything larger, smaller, or as it comes.
    Size(i8),
    /// The list at the left is slim, or whole again.
    List,
    /// Only the pane with the keyboard and the tabs, and all of it back.
    Alone,
    /// The main agent.
    Nova,
    /// What the pane with the keyboard shows is done with.
    Settle,
    /// A new pane beside the one with the keyboard.
    Split(Side),
    /// The tab used before this one; again and again while Ctrl is held, further back.
    LastTab,
    LastTabBack,
    /// Counted from 1, as they stand on top.
    Tab(u8),
    /// The keyboard goes to the next pane on this side.
    Pane(Side),
    Find,
    Escape,
}

/// A key as the toolkit names it: one letter in lower case, or `tab`, `escape`, `enter`, `left`, `right`, `up`, `down`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key<'a> {
    pub ctrl: bool,
    /// Cmd on a Mac, where it does what Ctrl does elsewhere.
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
    pub name: &'a str,
}

/// The keys, what they do, and what a menu calls it.
pub const KEYS: &[(&str, Command, &str)] = &[
    ("Ctrl+T", Command::New(Strip::Agent), "New tab"),
    ("Ctrl+Shift+T", Command::Reopen, "Open the last closed tab again"),
    ("Ctrl+W", Command::Close, "Close the tab"),
    ("Ctrl+E", Command::Settle, "Settle"),
    ("Ctrl+0", Command::Control, words::CONTROL),
    ("Ctrl+I", Command::Inbox, "Inbox beside the session"),
    ("Ctrl+,", Command::Settings, "Settings"),
    ("Ctrl+Shift+A", Command::Waiting, "Next that waits for you, and back"),
    ("Ctrl+Shift+U", Command::Usage, words::USAGE),
    ("Ctrl+J", Command::Nova, "Nova"),
    ("Ctrl+B", Command::List, "Slim list, or whole"),
    ("Ctrl+Shift+Enter", Command::Alone, "Only this pane, and all back"),
    ("Ctrl+D", Command::Split(Side::Right), "New session beside"),
    ("Ctrl+Shift+D", Command::Split(Side::Down), "New session below"),
    // On a Mac it is Control T, beside Command T (`here` and `desk_key` in the window). Ctrl with Alt types letters elsewhere.
    ("Alt+T", Command::NewHere, "New tab in this half"),
    ("Ctrl+Tab", Command::LastTab, "Last used tab"),
    ("Ctrl+Shift+Tab", Command::LastTabBack, "The other way round"),
    ("Ctrl+1", Command::Tab(1), "Tab 1"),
    ("Ctrl+2", Command::Tab(2), "Tab 2"),
    ("Ctrl+3", Command::Tab(3), "Tab 3"),
    ("Ctrl+4", Command::Tab(4), "Tab 4"),
    ("Ctrl+5", Command::Tab(5), "Tab 5"),
    ("Ctrl+6", Command::Tab(6), "Tab 6"),
    ("Ctrl+7", Command::Tab(7), "Tab 7"),
    ("Ctrl+8", Command::Tab(8), "Tab 8"),
    ("Ctrl+9", Command::Tab(9), "The last tab"),
    ("Alt+Left", Command::Pane(Side::Left), "Pane at the left"),
    ("Alt+Right", Command::Pane(Side::Right), "Pane at the right"),
    ("Alt+Up", Command::Pane(Side::Up), "Pane above"),
    ("Alt+Down", Command::Pane(Side::Down), "Pane below"),
    ("Ctrl+K", Command::Find, "Find anything"),
    ("Ctrl+=", Command::Size(1), "Everything larger"),
    ("Ctrl+-", Command::Size(-1), "Everything smaller"),
    ("Escape", Command::Escape, "Close what is open on top"),
];

pub fn command(key: Key) -> Option<Command> {
    let fits = |keys: &str| {
        let mut parts = keys.split('+').rev();
        let name = parts.next().unwrap_or("");
        let held: Vec<_> = parts.collect();
        let is = |part, on| held.contains(&part) == on;
        name.eq_ignore_ascii_case(key.name)
            && is("Ctrl", key.ctrl || key.cmd)
            && is("Shift", key.shift)
            && is("Alt", key.alt)
    };
    KEYS.iter().find(|(keys, ..)| fits(keys)).map(|(_, command, _)| *command)
}
