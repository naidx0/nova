//! What a person reads of a tool that Nova did not make. Each program writes the names of such tools in its own way, and the
//! servers behind them have theirs: all of it ends here in a verb and a thing. The name itself stays as it came wherever
//! something is kept under it.

/// Services by the names that people know them by. The key is that of their sign.
pub const SERVICES: &[(&str, &str)] = &[
    ("linear", "Linear"),
    ("notion", "Notion"),
    ("gmail", "Gmail"),
    ("github", "GitHub"),
    ("figma", "Figma"),
    ("stripe", "Stripe"),
    ("sentry", "Sentry"),
    ("vercel", "Vercel"),
    ("supabase", "Supabase"),
    ("canva", "Canva"),
    ("huggingface", "Hugging Face"),
    ("airtable", "Airtable"),
    ("cloudflare", "Cloudflare"),
    ("paypal", "PayPal"),
    ("intercom", "Intercom"),
    ("netlify", "Netlify"),
    ("posthog", "PostHog"),
    ("clickup", "ClickUp"),
    ("monday", "monday"),
    ("neon", "Neon"),
    ("webflow", "Webflow"),
    ("square", "Square"),
    ("zapier", "Zapier"),
    ("context7", "Context7"),
    ("deepwiki", "DeepWiki"),
    ("atlassian", "Jira"),
    ("slack", "Slack"),
    ("asana", "Asana"),
    ("hubspot", "HubSpot"),
    ("box", "Box"),
    ("google-calendar", "Google Calendar"),
    ("google-drive", "Google Drive"),
];

/// Before it, while it runs, and after.
pub type Verb = [&'static str; 3];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Used {
    /// The key of the service that it belongs to, when it is one that Nova knows.
    pub service: Option<&'static str>,
    /// Empty when its program gave a line of words in place of a name. Then `thing` is all of it.
    pub verb: Verb,
    pub thing: String,
    /// What it did that with: one word for one of them, and the place behind it.
    of: Option<(String, String)>,
}

const USE: Verb = ["Use", "Using", "Used"];
const SEARCH: Verb = ["Search", "Searching", "Searched"];

/// The first word of a tool's name, as most servers begin one.
const VERBS: &[(&[&str], Verb)] = &[
    (&["search", "find", "query", "lookup"], SEARCH),
    (&["read", "get", "fetch", "list", "view", "retrieve", "describe", "load"], ["Read", "Reading", "Read"]),
    (&["create", "add", "new", "make", "insert", "generate"], ["Create", "Creating", "Created"]),
    (&["update", "edit", "modify", "set", "change", "patch", "rename"], ["Change", "Changing", "Changed"]),
    (&["delete", "remove", "trash"], ["Delete", "Deleting", "Deleted"]),
    (&["send"], ["Send", "Sending", "Sent"]),
    (&["reply"], ["Reply to", "Replying to", "Replied to"]),
    (&["forward"], ["Forward", "Forwarding", "Forwarded"]),
    (&["post", "publish"], ["Post", "Posting", "Posted"]),
    (&["open", "navigate"], ["Open", "Opening", "Opened"]),
    (&["close"], ["Close", "Closing", "Closed"]),
    (&["archive"], ["Archive", "Archiving", "Archived"]),
    (&["move"], ["Move", "Moving", "Moved"]),
    (&["copy", "duplicate"], ["Copy", "Copying", "Copied"]),
    (&["share"], ["Share", "Sharing", "Shared"]),
    (&["upload"], ["Upload", "Uploading", "Uploaded"]),
    (&["download"], ["Download", "Downloading", "Downloaded"]),
    (&["save", "store"], ["Save", "Saving", "Saved"]),
    (&["draft"], ["Draft", "Drafting", "Drafted"]),
    (&["label", "tag"], ["Label", "Labeling", "Labeled"]),
    (&["comment"], ["Comment on", "Commenting on", "Commented on"]),
    (&["merge"], ["Merge", "Merging", "Merged"]),
    (&["draw"], ["Draw", "Drawing", "Drew"]),
    (&["check", "test", "validate"], ["Check", "Checking", "Checked"]),
    (&["run", "execute", "invoke"], ["Run", "Running", "Ran"]),
    (&["start", "trigger"], ["Start", "Starting", "Started"]),
    (&["stop", "cancel"], ["Stop", "Stopping", "Stopped"]),
];

/// No article stands before these.
const MANY: &[&str] =
    &["access", "content", "data", "feedback", "help", "history", "info", "mail", "metadata", "usage"];

/// Tools with names that say nothing to a person.
const OWN: &[(&str, Verb, &str)] = &[
    ("tool search", ["Search for", "Searching for", "Searched for"], "tools"),
    ("skill", USE, "a skill"),
    ("todo write", ["Write", "Writing", "Wrote"], "its task list"),
    ("todo", ["Write", "Writing", "Wrote"], "its task list"),
    ("notebook edit", ["Change", "Changing", "Changed"], "a notebook"),
];

pub fn used(name: &str) -> Used {
    both(name).0
}

/// The service that a tool belongs to: the key of its sign, empty for one that Nova does not know, and its name. And what the
/// tool does. Nothing: it belongs to none.
pub fn service(name: &str) -> Option<(&'static str, String, Used)> {
    let (used, place) = both(name);
    (!place.is_empty() && place != "Nova").then(|| (used.service.unwrap_or_default(), place, used))
}

/// With the name of what it belongs to, or nothing.
fn both(name: &str) -> (Used, String) {
    let name = name.trim();
    let made = |service, verb, thing: String| Used { service, verb, thing, of: None };
    let Some((server, tool)) = parts(name) else {
        // A line of its program, or something with a name of its own: "Chrome", "your Mac".
        let words = split(name);
        let low = words.join(" ").to_lowercase();
        if let Some((_, verb, thing)) = OWN.iter().find(|it| it.0 == low) {
            return (made(None, *verb, (*thing).into()), String::new());
        }
        let is_line = name.split_whitespace().count() > 2 && !name.starts_with("your ") && !name.starts_with("a ");
        let is_code = name.contains('_') || words.len() > 1 && !name.contains(char::is_whitespace);
        let it = match () {
            () if is_line => made(None, [""; 3], name.into()),
            () if is_code => does(None, "", &words),
            () => made(None, USE, name.into()),
        };
        return (it, String::new());
    };
    let (mut place, mut words) = (split(server), split(tool));
    // Whose sign-in it goes through is nothing that the tool is.
    for before in ["claude ai", "codex apps", "codex app", "mcp", "plugin"] {
        let before: Vec<_> = before.split(' ').collect();
        if starts(&place, &before) {
            place.drain(..before.len());
        }
    }
    while place.last().is_some_and(|it| ["mcp", "server"].contains(&&*it.to_lowercase())) {
        place.pop();
    }
    // Where one line is all there is between both, the first word is not all of the service. Then the rest stands in the tool.
    let all: Vec<_> = place.iter().chain(&words).cloned().collect();
    let known = (1..=all.len().min(3)).rev().find_map(|n| Some((n, known(&all[..n].concat())?)));
    if let Some((n, _)) = known {
        words = all[n.max(place.len())..].to_vec();
    }
    let known = known.map(|it| it.1);
    let place =
        known.map_or_else(|| place.iter().map(|it| capital(it)).collect::<Vec<_>>().join(" "), |it| it.1.into());
    // Many begin each tool with their own name.
    let own = bare(&place);
    if let Some(n) = (1..words.len()).find(|n| !own.is_empty() && bare(&words[..*n].concat()) == own) {
        words.drain(..n);
    }
    (does(known.map(|it| it.0), &place, &words), place)
}

impl Used {
    /// The same where its service stands beside it already: what was read or looked for is said by its name, `of`, and what was
    /// done there by its verb.
    pub fn beside(&self, place: &str, of: &str, n: usize) -> String {
        if n == 1 && self.looks() && !of.is_empty() {
            return of.into();
        }
        self.said(self.verb[2], place, of, n)
    }

    /// It only looks there, and changes nothing.
    pub fn looks(&self) -> bool {
        self.verb[2] == "Read" || self.verb[2] == SEARCH[2]
    }

    /// One step there, the same before it and after: "Read Receipt is one cent short", "Search for cent".
    pub fn does(&self, place: &str, of: &str) -> String {
        self.alone(self.verb[0], place, of)
    }

    /// The same while it is at it: "Reading Receipt is one cent short", "Searching for cent".
    pub fn now(&self, place: &str, of: &str) -> String {
        self.alone(self.verb[1], place, of)
    }

    /// And once it is over: "Read Receipt is one cent short", "Searched for cent".
    pub fn did(&self, place: &str, of: &str) -> String {
        self.alone(self.verb[2], place, of)
    }

    fn alone(&self, verb: &str, place: &str, of: &str) -> String {
        match self.verb {
            _ if of.is_empty() || !self.looks() => self.said(verb, place, of, 1),
            SEARCH => format!("{verb} for {of}"),
            _ => format!("{verb} {of}"),
        }
    }

    fn said(&self, verb: &str, place: &str, of: &str, n: usize) -> String {
        let thing = self.many(n);
        let thing =
            thing.strip_suffix(&format!(" in {place}")).or(thing.strip_prefix(place).map(str::trim)).unwrap_or(&thing);
        let says = format!("{verb} {thing}");
        let says = says.trim();
        if n == 1 && !of.is_empty() { format!("{says}, {of}") } else { says.into() }
    }

    /// Several behind their verb: "3 issues in Linear", "Gmail 3 times".
    pub fn many(&self, n: usize) -> String {
        match &self.of {
            Some((one, place)) if n > 1 => format!("{n} {}{place}", more(one)),
            _ if n > 1 => format!("{} {n} times", self.thing),
            _ => self.thing.clone(),
        }
    }
}

/// The verb of these words, and what it is done with.
fn does(service: Option<&'static str>, place: &str, words: &[String]) -> Used {
    let words: Vec<_> = words.iter().map(|it| it.to_lowercase()).collect();
    let found = words.first().and_then(|first| VERBS.iter().find(|it| it.0.contains(&&**first)));
    let at = if place.is_empty() { String::new() } else { format!(" in {place}") };
    let Some((_, verb)) = found else {
        let thing = match (words.join(" "), place) {
            (all, "") => all,
            (all, _) if all.is_empty() => place.into(),
            (all, _) => format!("{all}{at}"),
        };
        return Used { service, verb: USE, thing, of: None };
    };
    // Whatever stands behind these only says by what it was found.
    let rest =
        words[1..].split(|it| ["by", "for", "from", "with", "to", "in"].contains(&&**it)).next().unwrap_or_default();
    // Nova's own are sessions, and what several wrote to each other elsewhere is a conversation.
    let plain = |it: &String| match &**it {
        "thread" => "conversation".to_owned(),
        "threads" => "conversations".to_owned(),
        _ => it.clone(),
    };
    let what = rest.iter().map(plain).collect::<Vec<_>>().join(" ");
    let (thing, of) = match (*verb, &*what) {
        (SEARCH, _) if !place.is_empty() => (place.into(), None),
        (_, "") if place.is_empty() => ("something".into(), None),
        (_, "") => (at.trim_start().into(), None),
        (_, "me") => (format!("your profile{at}"), None),
        (_, what) if rest.last().is_some_and(|it| is_many(it)) => (format!("{what}{at}"), None),
        (_, what) => {
            let a = if what.starts_with(['a', 'e', 'i', 'o']) { "an" } else { "a" };
            (format!("{a} {what}{at}"), Some((what.to_owned(), at.clone())))
        }
    };
    Used { service, verb: *verb, thing, of }
}

/// The server and the tool in the ways that programs write both. Nothing: it is no such name.
fn parts(name: &str) -> Option<(&str, &str)> {
    let name = name.strip_prefix("mcp__").unwrap_or(name);
    if let Some((tool, rest)) = name.split_once(" (")
        && let Some(server) = rest.strip_suffix(" MCP Server)")
    {
        return Some((server, tool));
    }
    if let Some(both) = name.split_once("__") {
        return Some(both);
    }
    let words: Vec<_> = name.split(' ').collect();
    match words[..] {
        [tool, "of", server] => Some((server, tool)),
        // Two words with none of the signs of code are a name, as "Computer Use".
        [server, tool]
            if !server.is_empty() && tool.starts_with(char::is_lowercase) && !["your", "a"].contains(&server) =>
        {
            Some((server, tool))
        }
        _ => None,
    }
}

/// "searchThreads", "search_threads" and "search-threads" are two words.
fn split(name: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let letters: Vec<_> = name.chars().collect();
    for (at, c) in letters.iter().enumerate() {
        if !c.is_alphanumeric() {
            all.push(String::new());
            continue;
        }
        let before = at.checked_sub(1).map(|it| letters[it]);
        let begins = c.is_uppercase()
            && before.is_some_and(|it| {
                it.is_lowercase() || it.is_uppercase() && letters.get(at + 1).is_some_and(|it| it.is_lowercase())
            });
        if begins {
            all.push(String::new());
        }
        if let Some(last) = all.last_mut() {
            last.push(*c);
        }
    }
    all.retain(|it| !it.is_empty());
    all
}

fn starts(words: &[String], with: &[&str]) -> bool {
    words.len() >= with.len() && words.iter().zip(with).all(|(a, b)| a.eq_ignore_ascii_case(b))
}

fn known(words: &str) -> Option<(&'static str, &'static str)> {
    let words = bare(words);
    SERVICES.iter().copied().find(|(key, name)| bare(key) == words || bare(name) == words)
}

fn bare(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

fn is_many(word: &str) -> bool {
    MANY.contains(&word) || word.ends_with('s') && !word.ends_with("ss") && !word.ends_with("us")
}

fn more(one: &str) -> String {
    match one {
        one if one.ends_with(['s', 'x']) || one.ends_with("ch") || one.ends_with("sh") => format!("{one}es"),
        one if one.ends_with('y') && !["ay", "ey", "oy"].iter().any(|it| one.ends_with(it)) => {
            format!("{}ies", &one[..one.len() - 1])
        }
        one => format!("{one}s"),
    }
}

pub(crate) fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names as each program gives them to Nova. "seen": from its pretend agent or a talk that was recorded. The others
    /// are written as that program writes a tool of a server, with names that these services have.
    #[test]
    fn what_the_six_call_their_tools_ends_in_the_same_line() {
        let all = [
            ("Claude Code", "claude_ai_Gmail search_threads", "gmail", "Searched Gmail"),
            ("Claude Code", "claude_ai_Gmail get_thread", "gmail", "Read a conversation in Gmail"),
            (
                "Claude Code",
                "claude_ai_Google_Drive read_file_content",
                "google-drive",
                "Read file content in Google Drive",
            ),
            ("Claude Code", "claude_ai_ClickUp clickup_get_task", "clickup", "Read a task in ClickUp"),
            ("Claude Code", "claude_ai_Docusign createEnvelope", "", "Created an envelope in Docusign"),
            ("Claude Code", "linear-server list_issues", "linear", "Read issues in Linear"),
            ("Claude Code, seen", "nova color", "", "Used color in Nova"),
            ("Claude Code", "ToolSearch", "", "Searched for tools"),
            ("Codex", "codex_apps gmail_search_threads", "gmail", "Searched Gmail"),
            ("Codex", "linear get_issue", "linear", "Read an issue in Linear"),
            ("Codex", "say of robot", "", "Used say in Robot"),
            ("OMP, seen", "nova color", "", "Used color in Nova"),
            ("OMP", "gmail search_threads", "gmail", "Searched Gmail"),
            ("OMP", "google calendar_list_events", "google-calendar", "Read events in Google Calendar"),
            ("Grok Build, seen", "art__draw", "", "Drew in Art"),
            ("Grok Build", "gmail__search_threads", "gmail", "Searched Gmail"),
            ("Antigravity", "gmail__search_threads", "gmail", "Searched Gmail"),
            ("Antigravity", "search_threads (gmail MCP Server)", "gmail", "Searched Gmail"),
            ("Devin", "mcp__notion__notion-create-pages", "notion", "Created pages in Notion"),
            ("Devin", "mcp__gmail__search_threads", "gmail", "Searched Gmail"),
            ("a line of words, seen", "Read a.txt and b.txt", "", "Read a.txt and b.txt"),
            ("outside of Nova, seen", "Chrome", "", "Used Chrome"),
            ("outside of Nova, seen", "your Mac", "", "Used your Mac"),
            ("a tool nobody knows, seen", "frobnicate", "", "Used frobnicate"),
        ];
        for (who, name, service, line) in all {
            let it = used(name);
            let says = format!("{} {}", it.verb[2], it.thing);
            assert_eq!((says.trim_start(), it.service.unwrap_or_default()), (line, service), "{who}: {name}");
            assert!(!says.contains(['_']) && !says.to_lowercase().contains("claude ai"), "{who}: {says}");
        }
    }

    #[test]
    fn several_of_one_kind_are_a_number() {
        let says = |name: &str| used(name).many(5);
        assert_eq!(says("claude_ai_Gmail get_thread"), "5 conversations in Gmail");
        assert_eq!(says("gmail search_threads"), "Gmail 5 times");
        assert_eq!(says("linear get_issue"), "5 issues in Linear");
        assert_eq!(says("hubspot get_company"), "5 companies in HubSpot");
        assert_eq!(used("linear get_issue").many(1), "an issue in Linear");
    }
}
