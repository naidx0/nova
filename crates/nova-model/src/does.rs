//! What Nova can do, by the names that a person has for it, and which of its tools does that. The box offers it behind `@`,
//! and the host tells the agent how each begins.

/// Among the files of a message: something that Nova can do, which the person chose with `@`. `nova:tool/canvas`, or with
/// which one and its name behind it: `nova:tool/connector/linear/Linear`, `nova:tool/window/<id>/Invoices`.
pub const TOOL: &str = "nova:tool/";
pub const CANVAS: &str = "canvas";
pub const CONNECTOR: &str = "connector";
pub const WINDOW: &str = "window";

/// Who gets a list of Nova's tools: the main agent, one with others in its talk, one with nobody there, one that may
/// only read, and one that another program on this computer started.
pub const NOVA: &str = "nova";
pub const ROOM: &str = "room";
pub const ALONE: &str = "alone";
/// The same, where the person lets it read pages as them. One is this or `ALONE`.
pub const AS_YOU: &str = "as-you";
pub const READS: &str = "reads";
pub const PROGRAM: &str = "program";
/// What the host refuses to each of them whatever they say, so they do not hear of it. See `Host::used`.
pub const NOT_FOR: [(&str, &[&str]); 5] = [
    (
        ROOM,
        &[
            "inbox",
            "run",
            "draw",
            "find_tool",
            "use_tool",
            "borrow",
            "say",
            "start",
            "open",
            "remember",
            "plan",
            "settings",
        ],
    ),
    (ALONE, &["run", "draw", "borrow", "app", "open", "remember", "settings"]),
    (AS_YOU, &["draw", "borrow", "app", "remember", "settings"]),
    (READS, &["run", "draw", "borrow"]),
    (PROGRAM, &["inbox", "find_tool", "use_tool"]),
];

/// Whether one of these does not get this tool.
pub fn refused(who: &[&str], tool: &str) -> bool {
    NOT_FOR.iter().any(|(word, not)| who.contains(word) && not.contains(&tool))
}

pub struct Does {
    pub key: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    /// Who does not get this tool is not offered it.
    pub tool: &'static str,
}

impl Does {
    /// One tool opens pages and commands, and with nobody there it opens only pages.
    pub fn is_for(&self, who: &[&str]) -> bool {
        !refused(who, self.tool) && !(self.key == "terminal" && who.contains(&AS_YOU))
    }
}

const fn it(key: &'static str, name: &'static str, about: &'static str, tool: &'static str) -> Does {
    Does { key, name, about, tool }
}

pub const ALL: [Does; 9] = [
    it(CANVAS, "Canvas", "Draw beside the session", "draw"),
    it("browser", "Browser", "Open and use websites", "open"),
    it("terminal", "Terminal", "Run commands you see", "open"),
    it("library", "Library", "Files agents made", "start"),
    it("inbox", "Inbox", "Search your inbox", "inbox"),
    it("memory", "Memory", "Remember something for later", "remember"),
    it("plan", "Plan", "Write a step-by-step plan", "plan"),
    it("helper", "Helper", "Hand off a subtask", "start"),
    it(WINDOW, "Window", "Work in another app", "borrow"),
];

pub fn of(key: &str) -> Option<&'static Does> {
    ALL.iter().find(|it| it.key == key)
}

/// One of several, by what finds it again and by its name.
pub fn one(key: &str, which: &str, name: &str) -> String {
    format!("{TOOL}{key}/{which}/{}", name.replace('/', " "))
}

/// What was chosen: its key, which one, and what it is called.
pub fn chosen(what: &str) -> Option<(&str, &str, &str)> {
    let mut parts = what.strip_prefix(TOOL)?.splitn(3, '/');
    let key = parts.next()?;
    match (parts.next(), parts.next()) {
        (Some(which), Some(name)) => Some((key, which, name)),
        _ => of(key).map(|it| (key, "", it.name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_chosen_is_found_again_by_its_key_and_its_name() {
        for it in &ALL {
            assert_eq!(chosen(&format!("{TOOL}{}", it.key)), Some((it.key, "", it.name)));
            assert!((3..=4).contains(&it.about.split(' ').count()), "three or four words: {}", it.about);
        }
        assert_eq!(chosen(&one(CONNECTOR, "linear", "Linear")), Some(("connector", "linear", "Linear")));
        assert_eq!(chosen(&one(WINDOW, "7", "a/b")), Some(("window", "7", "a b")));
        assert_eq!([chosen("nova:tool/none"), chosen("nova:computer/Studio/x"), chosen("/tool/canvas")], [None; 3]);
    }
}
