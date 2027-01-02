//! Every line the interface says by itself, in one place. Plain words, no em dashes, no middle dots.

use crate::{Shape, Sign, chat::Helper, row::End};
use nova_model::brain::Met;
use nova_model::signals::{self, Means};
use nova_model::times::HOUR;
use nova_model::tools::{Did, Drawn, IN_FRONT, What, end_of};
use nova_model::used::used as of_tool;
use nova_model::{
    AskKind, Body, Call, CallState, Copied, Copying, Fares, Item, Kind, Ms, Needs, Rights, Sent, Thing, Tool, Why,
    by_name, files, first_line, plain_line, plugs,
    routines::{Came, Run},
};
use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub const CONTROL: &str = "Inbox";
pub const USAGE: &str = "Usage";
pub const CONNECTIONS: &str = "Connections";
pub const NEW: &str = "New tab";
/// The host's own name for a thread before its first message.
pub const NEW_THREAD: &str = nova_model::NEW;
/// The place of a session in no project. Its files lie in a folder of Nova's own.
pub const FIRST_SPACE: &str = "Home";
/// What the code calls that one, so that a folder of the person with the same name is never taken for it.
pub const NO_PROJECT: &str = "No project";
/// What it is, where one chooses it.
pub const OWN_FOLDER: &str = "Nova's own folder";
/// A session that Nova itself started, in the place of its project.
pub const WORKER: &str = "Nova worker";
pub const PLAN: &str = "Plan";
/// What an agent keeps for itself. A plan is what a person can change.
pub const OWN_LIST: &str = "The agent's list";
pub const MAKE_PLAN: &str = "Make it a plan";
pub const CHANGES: &str = "Changes";
pub const HELPERS: &str = "Helpers";
/// What one that did not get to its end hears when it is to try again: by itself, or through its session.
pub const GO_ON_HELPER: &str = "You did not get to your end. Look at what is there and go on.";
pub const LETS_GO_ON: &str = "Go on from where you were.";
pub const WINDOWS: &str = "Window";
pub const TRACE: &str = "Messages";
/// Beside a block of those that help, before one knows how many there are.
pub const THEIR_MESSAGES: &str = "Their messages";
pub const ALL_OF_SESSION: &str = "All of this session";
pub const SIGN_IN: &str = "Sign in";
/// The first group at the left, and the one for what somebody else shares.
pub const DEFAULT: &str = "Default";
pub const SHARED: &str = "Shared with you";
pub const NEW_GROUP: &str = "New group";
pub const THIS_COMPUTER: &str = "This computer";
pub const NOT_KNOWN: &str = "Not known";

/// The computer that one sits at, in the middle of a line.
pub fn this_one(system: &str) -> &'static str {
    match system {
        "macos" => "this Mac",
        "windows" => "this PC",
        _ => "this computer",
    }
}

/// What the engine of another computer says of itself, read here. `nick`: what that computer is called.
pub(crate) fn of_another(words: &str, nick: &str) -> String {
    words.replace("this computer", nick).replace("This computer", nick)
}

pub const SETTLED: &str = "Settled";
pub const SETTLE: &str = "Settle";

/// Behind "Settled": the way back, or with which session it went.
pub fn put_away(with: Option<&str>) -> String {
    with.map_or_else(|| "A new message reopens it".into(), |name| format!("Settled with {name}"))
}

/// Of what the box offers to say next: those agents work it out themselves.
pub fn costs(whose: Vec<String>) -> String {
    format!("Counts toward your plan with {}.", and(whose))
}

/// In the place of a new routine, where no agent could run one.
pub const NOBODY_ALONE: &str = "No agent on this computer can run on its own yet";
/// In the place of an invitation.
pub const NOT_WITH_OTHERS: &str = "This model doesn't work in shared sessions. Choose another";

/// What an agent cannot be told, behind its name in the list of models.
pub fn cannot_hold(rights: Rights) -> &'static str {
    if rights == Rights::Reads { "no read-only mode" } else { "can't ask first" }
}

/// Under Auto: whose maker has no mode in which it decides what is risky.
pub fn asks_instead(whose: Vec<String>) -> String {
    let ask = if whose.len() == 1 { "asks" } else { "ask" };
    format!("{} {ask} first instead", and(whose))
}

/// Over the box, before one sends.
pub fn held_back(rights: Rights) -> &'static str {
    if rights == Rights::Reads { "No read-only mode" } else { "Can't ask first" }
}

/// Who still may do more than the person just said.
pub fn as_begun(many: usize) -> String {
    match many {
        1 => "One running session keeps its old permissions".into(),
        _ => format!("{many} running sessions keep their old permissions"),
    }
}

/// Its program does not say who settled that.
pub fn forbidden(label: &str) -> String {
    format!("{label} isn't allowed to run without asking here")
}

/// The way out of it, and what is so then.
pub fn lets(next: Rights) -> (&'static str, &'static str) {
    if next == Rights::Asks {
        ("Let agents ask first", "Agents now ask first")
    } else {
        ("Let agents run without asking", "Agents no longer ask")
    }
}

pub const GONE_TAB: &str = "No longer available";
pub const GONE_LINK: &str = "No longer available";

pub const ASK_FIRST: &str = "Ask an agent, or type a web address";
pub const ASK_MORE: &str = "Ask a follow-up";
/// In the box of Nova.
pub const ERRAND: &str = "Ask Nova to do something";
pub const ADD_TO_IT: &str = "Add to this task";
pub const CHOOSE_MODEL: &str = "Choose a model";

pub const SEND: &str = "Send";
pub const STOP: &str = "Stop";
pub const STOP_COMMAND: &str = "Stop this command";
pub const STOPPING: &str = "Stopping";
pub const SLOW_STOP: &str = "Still stopping. You can force it. Your session is kept.";
pub const END_NOW: &str = "Force stop";
pub const SHORTEN: &str = "Compact memory";
/// In place of `nova_model::GO_ON`.
pub const WENT_ON: &str = "Continues where it stopped.";
pub const SEND_AGAIN: &str = "Send again";
/// The same on the card, where the message does not stand.
pub const SEND_IT_AGAIN: &str = nova_model::SEND_IT_AGAIN;
pub const SEND_NOW: &str = "Send now";
pub const STOPS_NEXT: &str = "Press Esc again to stop";
/// Beside a command that could not be ended by itself.
pub const STOP_TURN: &str = "Stop the agent";
/// What an agent hears when the person is done with a page it had.
pub const GO_ON: &str = "I am done on the page. What I changed stays. Go on.";
pub const GO_ON_WINDOW: &str = "I am done in the window. Go on.";
pub const TAKE_BACK: &str = "Undo";
pub const CANCEL: &str = "Cancel";
pub const ALLOW: &str = "Allow";
pub const ALLOW_ALWAYS: &str = "Always allow this";
/// On the computer of that session, for that agent.
pub const ALLOW_LASTING: &str = "Always allow in every session";
/// Nova cannot tell it apart from others, so what it holds for is up to the program that asked.
pub const ALLOW_THEIRS: &str = "Always allow, by the agent's own rules";
/// What that button said before. Who types it still means it, and never the one of another reach.
pub(crate) fn always_before(button: &str) -> Option<&'static str> {
    match button {
        ALLOW_LASTING => Some("always allow this, in every session"),
        ALLOW_THEIRS => Some("always, by its program's own rules"),
        _ => None,
    }
}
pub const DISALLOW: &str = "Remove from always allowed";
pub const DENY: &str = "Don't allow";
/// Each of them says yes by itself to what an agent wants to do, but for "do", which needs one more.
pub(crate) const YES: [&str; 10] = ["yes", "y", "yeah", "ok", "okay", "sure", "allow", "go", "do", "run"];
/// They may stand beside one that does.
pub(crate) const WITH_YES: [&str; 3] = ["ahead", "it", "please"];
pub(crate) const NO: [&str; 9] =
    ["no", "n", "nope", "don't", "dont", "do not allow", "don't allow", "dont allow", "deny"];
pub const LATER: &str = "Later";
pub const OPEN: &str = "Open";
pub const REPLY: &str = "Reply";
pub const DONE: &str = "Done";
pub const AT_ITS_LIMIT: &str = "Limit reached";
/// An answer that came from an old message, or from a place that did not know yet.
pub const ANSWERED: &str = "Already answered";
pub const UNDO: &str = "Undo";

/// Where a line of the last four weeks begins. That is so on every day, so no clock says it.
pub const WEEKS: &str = "4 weeks ago";
pub const TAKEN_BACK: &str = "undone";
/// Of a drawing.
pub const UNSEEN: &str = "changed since you closed it";
/// Agents write behind an answer that they would take it. What it is called without that.
pub fn advised(label: &str) -> Option<&str> {
    const SAYS: &str = "(recommended)";
    let at = label.len().checked_sub(SAYS.len()).filter(|at| label.is_char_boundary(*at))?;
    label[at..].eq_ignore_ascii_case(SAYS).then(|| label[..at].trim_end())
}

pub const OWN_WORDS: &str = "Or type your own answer";
/// While a plan waits for Start.
pub const CHANGE_PLAN: &str = "Or describe what to change";
/// The same where only a yes or a no counts.
pub const INSTEAD: &str = "Or tell it what to do instead";
/// The same, once there are words in the box.
pub const YOUR_ANSWER: &str = "Your answer";
pub const DO_THIS: &str = "Do this instead";
/// Several stand there, and the words are for this one. `free`: it takes own words. Else they are a no, and what to do instead.
pub fn answers_to(asks: &str, free: bool) -> String {
    format!("{} \"{asks}\"", if free { "Your answer to" } else { "Instead of" })
}
pub const LATER_TODAY: &str = "Later today";
pub const TOMORROW: &str = "Tomorrow";
pub const OFF_THE_LIST: &str = "Remove from this list";
pub const TAKEN_OFF: &str = "Removed from this list";
pub const GIVE: &str = "Send to agent";
pub const CHECK: &str = "Ask an agent to check";

/// In place of the second line of a thread where something is typed and not sent.
pub const DRAFT: &str = "Draft";
pub const TAKE_IT: &str = "Use it";
pub const BOTH: &str = "Both";
pub const DISCARD: &str = "Discard";
/// A draft of another device stays there, and is offered again once it changes.
pub const NOT_NOW: &str = "Not now";
/// What a card of the host calls the way that changes nothing. It goes over the wire and is kept, so it stays as it is.
pub const LEAVE_IT: &str = "Leave it";

/// How a button of a card is called for the person. Hosts of every age send the words at the left, and keep them.
pub fn of_choice(label: &str) -> &str {
    match label {
        LEAVE_IT => "Dismiss",
        "All right" => "OK",
        "Look at it" => OPEN,
        "Another plan" => "Choose another plan",
        "Keep it" => "Keep",
        "Try again" => "Retry",
        "Go on" => "Resume",
        "Take over" => "Apply",
        "Throw away" => DISCARD,
        "Let them go on" => "Resume",
        "Get it" => "Download",
        "Tell it all again" => "Resend full history",
        "Go on with this account" => "Continue with this account",
        nova_model::SEND_IT_AGAIN => "Send again",
        nova_model::LOOKS => CHECK,
        nova_model::RUN_AGAIN => "Rerun on GitHub",
        nova_model::QUIET => "Mute until it gets worse",
        nova_model::DONE_THERE => "Mark as done",
        nova_model::SOLVED => "Mark as resolved",
        nova_model::SETTLED => "Resolve",
        _ => label,
    }
}
pub const STRANGE: &str = "This window and Nova's background process have different versions. They update when nothing is running. \
                           If not, quit Nova everywhere and reopen it.";
pub const CLOSED: &str = "You don't have access to this session. Ask its owner for a new invitation.";
/// What engines of every age send or keep for one thing, as the person reads it. Those of other ages know it by the words at
/// the left, and so does the agent, where it hears them.
pub fn of_note(text: &str) -> &str {
    match text {
        nova_model::STRANGE => STRANGE,
        nova_model::CLOSED => CLOSED,
        nova_model::NOT_BACK => "Couldn't undo this.",
        nova_model::NOT_ENDED => "Couldn't stop it",
        nova_model::NOT_LET => {
            "macOS hasn't allowed it yet. In System Settings, Privacy & Security, turn on ChatGPT Computer Use under \
             Accessibility and under Screen Recording."
        }
        nova_model::plans::AT_LIMIT => "The agent's plan limit is reached.",
        "Nova ended in the middle of this, and it goes on." => "Resumed after Nova restarted",
        nova_model::HAD_ENDED_GOES_ON => "It had already finished. What's running now continues.",
        _ => text,
    }
}
pub const TYPED_BEFORE_IT_WENT: &str = "You typed this earlier";
pub const UNREADABLE: &str = "Nova couldn't read a file. A copy was kept";
pub const DISK: &str = "Disk full. Free up space to send messages";
pub const DISK_TYPED: &str = "Disk full. Free up space to save your draft";
/// The window closes.
pub const DISK_LEAVES: &str = "The disk is full. Free up space before you press OK, or your last message is lost.";
/// What the disk refuses beside words when the window closes.
pub struct Unkept {
    /// Its name, and why.
    pub says: String,
    /// It is kept elsewhere, and the next start has it.
    pub comes_back: bool,
}

/// The same in one question with what else was refused, a line for each.
pub fn leaves(typed: bool, unkept: &[Unkept]) -> String {
    let mut lines: Vec<String> = typed.then(|| DISK_LEAVES.into()).into_iter().collect();
    lines.extend(unkept.iter().map(|it| match it.comes_back {
        true => format!("{} It returns when Nova restarts.", it.says),
        false => it.says.clone(),
    }));
    if unkept.iter().any(|it| !it.comes_back) {
        lines.push("OK tries again. Anything that fails again is lost.".into());
    }
    lines.join("\n\n")
}
pub const TWIN: &str = "This computer is already added";
pub const NO_PLAN: &str = "No data yet";
/// The same while somebody can be signed in.
pub const NO_PLAN_YET: &str = "Sign in to see your plan";
/// Who is away. One sits at this computer, so of the two only Nova's engine can be gone there.
pub const ENGINE: &str = "Nova";
/// In the note of an older engine, after the name of the agent.
pub const RESTED: &str = " had nothing to do for a while, so Nova ended its program.";
pub const ENGINE_AWAY: &str = "Nova isn't responding";
/// In the place of a talk that is not here yet.
pub const SHOWS_LATER: &str = "The session loads when it's back online";
/// The same where the line that says who is away stands elsewhere.
pub fn shows_when(name: &str) -> String {
    format!("The session loads when {name} is back online")
}
/// While a line to it is made.
pub fn connects(computer: &str) -> String {
    format!("Connecting to {computer}")
}

/// Of a letter that was sent in that moment.
pub(crate) fn line_broke(computer: &str) -> String {
    let (it, to) = if computer.is_empty() { ("it", String::new()) } else { (computer, format!(" to {computer}")) };
    format!("Lost the connection{to}. You'll see whether it was sent once {it} is back online.")
}
pub(crate) fn did_not_arrive(computer: &str) -> String {
    let to = if computer.is_empty() { String::new() } else { format!(" to {computer}") };
    format!("Not sent. Lost the connection{to}. Press Send again.")
}

pub(crate) const FIRST_ONE_WENT: &str = "The first message was sent with the earlier text. This one wasn't.";

pub(crate) fn of_letter(it: &nova_model::wrote::Wrote, words: &str) -> String {
    let name = if it.says.subject.is_empty() { "Your email" } else { &it.says.subject };
    format!("{name}: {words}")
}

/// Of a letter that the person sent.
pub(crate) fn did_not_go(it: &nova_model::wrote::Wrote) -> String {
    let name = if it.says.subject.is_empty() { "Your email" } else { &it.says.subject };
    if it.stage == nova_model::wrote::Stage::Unknown {
        return format!("\"{name}\" may have been sent. Check your mailbox.");
    }
    format!("\"{name}\" wasn't sent. {}.", it.wrong.trim_end_matches('.'))
}

pub const COMPUTER_AWAY: &str = "Its computer is offline";
/// Of a computer to which no line came about in a minute. It can be awake in a net that lets nothing through.
pub const SILENT: &str = "Not responding";
/// No line came about, and nobody knows whether it is away.
pub const COMPUTER_SILENT: &str = "Its computer isn't responding";
/// The computer did not take what they chose, and a question is open.
pub const CHOOSE_AGAIN: &str = "That didn't go through. Choose again";
pub const BACK_IN_THE_BOX: &str = "Your text is in the message box";
/// What a later version made and this one has no words for.
pub const NEWER_ITEM: &str = "Update Nova to see this";
pub const NEWER_THING: &str = "Update Nova to open this";
pub const NEWER_ROWS: &str = "Update Nova to see all of it";

/// In the place of the model, until it is known who can answer.
pub const LOOKS_FOR_AGENTS: &str = "Finding your agents";
pub const FIND_MODEL: &str = "Find a model";
pub const FOR_NEW: &str = "Set as default";
pub const FIND: &str = "Search";

/// Where something counts, a project by its name.
pub fn in_project(name: &str) -> String {
    if name == NO_PROJECT { "No project".into() } else { format!("In {name}") }
}

/// Behind the name of one whose program answers and names no model.
pub fn without_models(it: &nova_model::AgentInfo) -> &'static str {
    if it.lacks_model() { "has no models yet" } else { "couldn't load models" }
}

/// The same under its name.
pub fn without_models_under(it: &nova_model::AgentInfo) -> &'static str {
    if it.lacks_model() { "No models yet" } else { "Couldn't load models" }
}

/// The same where the words before it say that it is a place.
pub fn plain_project(name: &str) -> &str {
    if name == NO_PROJECT { "No project" } else { name }
}

/// In the list of a helper that works where this window does not reach.
pub const MODELS_ELSEWHERE: &str = "This runs on another computer. Choose its model there.";

pub fn no_model(find: &str) -> String {
    format!("No models match \"{find}\".")
}

/// The address and the name of the page or the file, when what was typed is one and not a message. On one's own computer it
/// is the port that tells one site from another.
pub fn address(text: &str) -> Option<(String, String)> {
    let text = text.trim();
    let file = files::file_path(text).unwrap_or_else(|| text.into());
    if let Some(file) = files::whole(&file).and(files::within("".as_ref(), &file)).and_then(|it| files::there(&it)) {
        return Some(file);
    }
    let (scheme, rest) = text.split_once("://").unwrap_or(("", text));
    let host = rest.split(['/', '?', '#']).next()?;
    let (name, port) = host.split_once(':').unwrap_or((host, ""));
    let plain = |c: char| c.is_alphanumeric() || c == '-';
    let labels: Vec<_> = name.split('.').collect();
    let last = labels.last()?;
    let local = name == "localhost" || labels.len() == 4 && labels.iter().all(|l| l.parse::<u8>().is_ok());
    let domain = labels.len() > 1 && nova_model::is_top(last);
    let known = local || scheme.starts_with("http") || domain;
    let fits = matches!(scheme, "" | "http" | "https")
        && !text.contains(char::is_whitespace)
        && labels.iter().all(|l| !l.is_empty() && l.chars().all(plain))
        && port.bytes().all(|c| c.is_ascii_digit());
    let usual = if local { "http" } else { "https" };
    let url = if scheme.is_empty() { format!("{usual}://{text}") } else { text.into() };
    (fits && known).then(|| (url, if local { host } else { name.strip_prefix("www.").unwrap_or(name) }.into()))
}

/// The port of an address on this computer, under whichever of its names: they all lead to the same server.
pub fn door(url: &str) -> Option<u16> {
    let host = url.split_once("://").filter(|it| it.0.starts_with("http"))?.1.split(['/', '?', '#']).next()?;
    let port = ["localhost", "127.0.0.1", "[::1]", "0.0.0.0"].iter().find_map(|name| host.strip_prefix(name))?;
    if port.is_empty() { Some(80) } else { port.strip_prefix(':')?.parse().ok() }
}

/// What was typed names a file, and there is none.
pub fn no_file(typed: &str) -> Option<String> {
    let gone = files::means_file(typed) && address(typed).is_none();
    gone.then(|| format!("Can't find the file {}.", files::names(&file_link(typed).0).next().unwrap_or(typed)))
}

/// The address and the name of what these words lead to, when they are nothing else. A site of this computer needs no scheme.
pub fn site(text: &str) -> Option<(String, String)> {
    let local = files::local(text);
    let leads = local.is_some() || text.contains("://");
    leads.then(|| address(local.as_deref().unwrap_or(text)))?
}

/// The file that a link names, and the line in it: `src/pay.ts:12:3`, `src/pay.ts#L12`, `file:///C:/a%20b.ts`.
pub fn file_link(link: &str) -> (String, Option<u32>) {
    // Only a complete location at the end counts. Decode escaped filename characters afterwards.
    let (mut path, mut line) = (link.trim(), None);
    for sign in ['#', ':', ':'] {
        let Some((rest, mark)) = path.rsplit_once(sign) else { continue };
        let number = |s: &str| {
            let s = if sign == '#' { s.strip_prefix(['L', 'l']).unwrap_or(s) } else { s };
            s.bytes().all(|b| b.is_ascii_digit()).then(|| s.parse::<u32>().ok()).flatten()
        };
        let (start, end) = mark.split_once('-').unwrap_or((mark, mark));
        if let Some(n) = number(start)
            && number(end).is_some()
            && !rest.is_empty()
            && (sign == '#' || rest.len() > 1)
        {
            (path, line) = (rest, Some(n));
        }
    }
    let mut path = files::plain(path.strip_prefix("file://").unwrap_or(path)).replace('\\', "/");
    if matches!(path.as_bytes(), [b'/', d, b':', b'/', ..] if d.is_ascii_alphabetic()) {
        path.remove(0);
    }
    (path, line)
}

/// What somebody made, by its address: its name, and what it is in one word.
pub fn made(url: &str) -> (String, &'static str) {
    match files::file_path(url) {
        Some(path) => (plugs::called(&path).into(), files::FileKind::of(&path).word()),
        None => (url.split_once("://").map_or(url, |it| it.1).trim_end_matches('/').into(), "Page"),
    }
}

/// The ends of names that are text or a program's own, also with no folder before them. `desk.rows` is none.
const FILES: &str = " docx heic lock log pptx txt xlsx zip ";

pub use nova_model::files::is_code;

/// Whether these words are nothing but the name of a file: `notes.md`, `src/pay.ts:12`.
pub fn is_file(text: &str) -> bool {
    let file = file_link(text).0;
    let end = file.rsplit_once('.').map(|(_, end)| format!(" {} ", end.to_ascii_lowercase()));
    let known = files::FileKind::of(&file) != files::FileKind::Text;
    let away = text.trim_start_matches("file://").contains("://");
    !away
        && !text.contains(char::is_whitespace)
        && end.is_some_and(|end| known || FILES.contains(&end) || files::CODE.contains(&end))
}

/// Where the name begins that a file has in a sentence. Its folder is on its card. A name that many files have keeps the
/// folder it lies in: `talk/mod.rs`.
pub fn name_in(path: &str) -> usize {
    const OF_MANY: &[&str] = &[
        "mod", "lib", "main", "index", "init", "__init__", "readme", "skill", "page", "route", "layout", "package",
        "cargo", "agents", "claude",
    ];
    let cut = |upto: usize| path[..upto].rfind(['/', '\\']);
    let Some(last) = cut(path.len()) else { return 0 };
    let name = path[last + 1..].split('.').next().unwrap_or_default().to_ascii_lowercase();
    if OF_MANY.contains(&&*name) { cut(last).map_or(0, |it| it + 1) } else { last + 1 }
}

/// A path in one short line: never the whole way to the home folder, and the middle goes first.
pub fn short_path(path: &str) -> String {
    const MOST: usize = 48;
    // On Windows an agent may write it with the other stroke.
    let path = &if path.get(1..3) == Some(":\\") { path.replace('\\', "/") } else { path.into() };
    let parts: Vec<_> = path.split('/').collect();
    let path = match &parts[..] {
        ["", "Users" | "home", _] => "~".into(),
        ["", "Users" | "home", _, rest @ ..] => format!("~/{}", rest.join("/")),
        [disk, "Users", _, rest @ ..] if disk.ends_with(':') => format!("~/{}", rest.join("/")),
        _ => path.clone(),
    };
    let long = path.chars().count();
    if long <= MOST {
        return path;
    }
    // The end says more than the beginning.
    let name = path.rsplit('/').next().map_or(0, |name| name.chars().count() + 1);
    let end = name.clamp(MOST / 2, MOST - 12);
    let first: String = path.chars().take(MOST - end - 1).collect();
    let last: String = path.chars().skip(long - end).collect();
    format!("{first}…{last}")
}

/// The word beside a mark, and what a screen reader says for it.
pub fn sign(sign: Sign) -> &'static str {
    match sign {
        Sign::None => "",
        Sign::Works(shape) => doing(shape),
        Sign::Waits => "Waiting",
        Sign::NeedsYou => "Needs you",
        Sign::New => "Done, unread",
        Sign::Seen => "Done",
        Sign::Limit => "Limit",
        Sign::Stopped => "Failed",
    }
}

pub const A_QUESTION: &str = "a question";
pub const ASKS_SOMETHING: &str = "Has a question for you";

/// What a question is about, behind the name of a project.
pub fn waits_for_you(ask: &nova_model::Ask) -> &'static str {
    match &ask.kind {
        _ if ask.window.is_some() => "share a window",
        _ if ask.needs == Some(Needs::Mouse) => "use your mouse",
        _ if ask.needs == Some(Needs::Turn) => "needs your help",
        AskKind::Permission { tool, .. } => match tool {
            Tool::Run => "run a command",
            Tool::Write => "edit a file",
            Tool::Read => "read a file",
            Tool::Search => "search",
            Tool::Web => "use the web",
            Tool::Agent => "start a helper",
            Tool::Other(_) => "use a tool",
        },
        AskKind::Choice { options, .. } if !options.is_empty() => "choose",
        AskKind::Choice { .. } => A_QUESTION,
    }
}

pub fn doing(shape: Shape) -> &'static str {
    match shape {
        Shape::Think => "Thinking",
        Shape::Read => "Reading",
        Shape::Write => "Editing",
        Shape::Run => "Running",
        Shape::Helpers => "Helpers working",
    }
}

pub fn kind(kind: &Kind) -> &'static str {
    match kind {
        Kind::Thread { .. } => "Session",
        Kind::Page { .. } => "Page",
        Kind::Terminal { .. } => "Terminal",
        Kind::Room => "Shared session",
        Kind::Unknown(_) => "New item",
    }
}

/// The verb of a line of work: while it runs, and after. Of one that was cut off nobody knows whether it began.
pub fn verb(tool: &Tool, state: CallState) -> &'static str {
    let (began, runs, did) = match tool {
        Tool::Read => ("Read", "Reading", "Read"),
        Tool::Search => ("Search", "Searching", "Searched"),
        Tool::Write => ("Edit", "Editing", "Edited"),
        Tool::Run => ("Run", "Running", "Ran"),
        Tool::Web => ("Open", "Opening", "Opened"),
        Tool::Agent => ("Ask", "Asking", "Asked"),
        Tool::Other(name) => of_tool(name).verb.into(),
    };
    match state {
        CallState::CutOff => began,
        CallState::Running => runs,
        CallState::Refused => NOT_ALLOWED,
        CallState::Done | CallState::Failed => did,
    }
}

/// Who was set aside had been asked all the same, and what the clock ended had run.
pub(crate) fn verb_of(call: &Call) -> &'static str {
    let began = call.result == ASIDE || call.is_by_the_clock();
    verb(&call.tool, if began { CallState::Failed } else { call.state })
}

/// Neither of them names anything that it has in hand.
pub fn says_nothing(line: &str) -> bool {
    [WAITS, AT_WORK, AT_WORK_BEFORE].contains(&line)
}

/// What it does with nothing but its model.
pub fn is_its_own(line: &str) -> bool {
    [WAITS, LOOKS, AT_WORK, AT_WORK_BEFORE, THINKING, WRITES].contains(&line) || tries(line)
}

/// Its request got no answer, and its program sends it once more. The engine says why: "Overloaded. Trying again, 2 of 10".
pub fn tries(line: &str) -> bool {
    line.contains(nova_model::TRIES)
}

/// It has the message and says nothing for a while. The engine says how long Nova waits: "No answer yet. Nova waits 2
/// minutes".
pub fn is_silent(line: &str) -> bool {
    line.starts_with("No answer yet. ")
}

/// The same line while it still waits before that: "Overloaded. Again in 8 s, 2 of 10". `ms`: since it tries.
pub fn tries_in(line: &str, ms: Ms) -> String {
    if ms >= 0 { line.into() } else { line.replacen(nova_model::TRIES, &format!(". Again in {}", counts(-ms)), 1) }
}

pub const THINKING: &str = "Thinking";
/// What was sent is on its way, and nothing at all has come back.
pub const WAITS: &str = "Waiting for the model";
pub const STARTING: &str = "Starting";
/// Before its turn begins, when that takes long. As the engine says it.
pub const LOOKS: &str = "Looking at the project";
/// It has answered, and says of this moment neither what it thinks nor what it does.
pub const AT_WORK: &str = "Working";
/// The same from a computer with a Nova before 0.0.15. `Chat::now` says it too, and nobody reads it: over the box "Working" stands for
/// a step, and who has none in hand thinks.
pub(crate) const AT_WORK_BEFORE: &str = "At work";
pub const SHORTENS: &str = "Compacting memory";
pub const COMPACTED: &str = "Memory compacted";
pub const WRITES: &str = "Writing";
/// To another session, whose name stands in the talk.
pub const SENDS: &str = "Sending a message";
pub const THOUGHT: &str = "Thought";
pub const HEARD: &str = "Reply from";
pub const FAILED: &str = "failed";
pub const HALTED: &str = "stopped";
/// Of a helper that did not get to its end and is decided, alone and behind a number.
pub const ASIDE: &str = "Dismissed";
pub const PUT_ASIDE: &str = "dismissed";
pub const CUT_OFF: &str = "interrupted";
/// Behind what is known of a turn whose beginning is not here.
pub(crate) const MORE_BEFORE: &str = ", and more earlier";
/// In the place of a thing that an agent only had by its number.
pub const GONE: &str = "something that doesn't exist";
/// What came of a look for such a thing.
pub const MISSING: &str = "not found";
pub const NOT_ALLOWED: &str = "Not allowed";
/// A question that was left open.
pub const SKIPPED: &str = "Skipped";
/// It wanted another browser, and got the page in Nova.
pub const KEPT: &str = "Opened in Nova";

pub fn many(n: usize, one: &str, more: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {more}") }
}

/// Whether both are told in one line: also the same tool as two programs name it.
pub fn is_same(a: &Tool, b: &Tool) -> bool {
    a == b || matches!((a, b), (Tool::Other(a), Tool::Other(b)) if of_tool(a) == of_tool(b))
}

/// A file's own name, or the first line of a command.
pub fn short(tool: &Tool, target: &str) -> String {
    match tool {
        Tool::Other(name) if target.is_empty() => of_tool(name).thing,
        Tool::Other(name) => {
            format!("{}, {}", of_tool(name).thing, by_name(target.lines().next().unwrap_or("").trim()))
        }
        Tool::Read | Tool::Write => plugs::called(target).into(),
        Tool::Run => nova_model::shown_command(target),
        Tool::Search => searched(target),
        Tool::Agent => nova_model::short_job(target.lines().next().unwrap_or("").trim()),
        Tool::Web => {
            let it = target.lines().next().unwrap_or("").trim();
            without_scheme(it).unwrap_or(it).into()
        }
    }
}

/// How much two sessions said to each other in one turn.
pub fn messages(many: usize) -> String {
    self::many(many, "message", "messages")
}

/// "the code for getApiKey". A pattern of signs says nothing to a person, so it is only "the code", and stands under the line.
fn searched(target: &str) -> String {
    searched_in("the code", target)
}

/// "for round(" is a word of the code as its agent wrote it. What only a program reads has other signs.
pub(crate) fn searched_in(place: &str, target: &str) -> String {
    let what = target.trim();
    let plain = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.' | ':' | '/' | '(' | ')');
    if what.contains(char::is_alphanumeric) && what.chars().all(plain) {
        format!("{place} for {what}")
    } else {
        place.into()
    }
}

/// One thing that the agent does or did: "Running npm test". While it does not say yet on what: "Editing a file".
pub fn line(call: &Call) -> String {
    if let Some(why) = purpose(call) {
        return why.into();
    }
    let thing = short(&call.tool, &call.target);
    let verb = if call.is_in_nova() { KEPT } else { verb_of(call) };
    let some = match call.tool {
        Tool::Read | Tool::Write => " a file",
        Tool::Run => " a command",
        Tool::Agent => " an agent",
        Tool::Web => " a page",
        Tool::Search | Tool::Other(_) => "",
    };
    match (&call.tool, thing.as_str()) {
        (_, "") => format!("{verb}{some}"),
        (Tool::Agent, _) => format!("{verb}{some}: {thing}"),
        (Tool::Web, thing) if !call.target.contains("://") => {
            let looks = if call.state == CallState::Running { "Searching" } else { "Searched" };
            format!("{looks} the web for {thing}")
        }
        _ => format!("{verb} {thing}").trim_start().into(),
    }
}

/// The same in Nova's own talk, as one would text it: "Running a command". Nothing for a thought or for a word of Nova's own that
/// was refused.
pub fn small(item: &Item) -> Option<String> {
    let (verb, thing) = match &item.body {
        Body::Call(call) => match &call.tool {
            Tool::Run => ("Running", "a command".into()),
            Tool::Agent => ("Asking", "a helper".into()),
            Tool::Search => ("Searching", String::new()),
            Tool::Web => match call.target.split_once("://") {
                Some((_, rest)) => ("Opening", rest.split(['/', '?', '#']).next().unwrap_or(rest).into()),
                None => ("Searching", "the web".into()),
            },
            Tool::Other(name) => (verb(&call.tool, CallState::Running), of_tool(name).thing),
            tool => (verb(tool, CallState::Running), short(tool, &call.target)),
        },
        Body::Did(did) if did.no.is_none() => (did.now()?, named(did)),
        _ => return None,
    };
    Some(format!("{verb} {thing}").trim().into())
}

/// What an agent did something with. A file by its own name, and nothing by a bare number, which only the agent has.
pub fn named(did: &Did) -> String {
    let is_file =
        did.name.starts_with(['/', '~']) || did.name.as_bytes().get(1..3).is_some_and(|it| it == b":\\" || it == b":/");
    if let Some(drew) = did.drew.as_ref().filter(|_| did.what == What::Drew) {
        return shapes(&[did]).map_or_else(|| drew.name.clone(), |it| format!("{it} on {}", did.name));
    }
    if let Some((_, rest)) = did.of_routine() {
        return rest.split_once(": ").map_or_else(|| rest.into(), |(when, what)| format!("{what}, {when}"));
    }
    match did.called() {
        // The words of a letter, as they are.
        name if did.leads.is_some() && did.lent().is_none() => name.into(),
        name if end_of(name).is_some() => GONE.into(),
        name if is_file => plugs::called(name).into(),
        name => by_name(without_scheme(name).unwrap_or(name)),
    }
}

/// The same in a line for several steps: of a page the name of its site, for the whole address is in its own line.
fn in_short_of(did: &Did) -> String {
    match without_scheme(did.called()) {
        Some(bare) => bare.split(['/', '?', '#']).next().unwrap_or(bare).into(),
        None => named(did),
    }
}

/// An address as one says it: "example.com/prices".
pub(crate) fn without_scheme(name: &str) -> Option<&str> {
    let at = ["https://", "http://"].iter().find(|it| name.starts_with(**it))?;
    let bare = name[at.len()..].trim_end_matches('/');
    Some(bare.strip_prefix("www.").unwrap_or(bare)).filter(|it| !it.is_empty())
}

/// What came onto a drawing: how many shapes, and one alone by its name. The words on all of them would be a list.
fn shapes(all: &[&Did]) -> Option<String> {
    let drew: Vec<_> = all.iter().filter_map(|it| it.drew.as_ref()).collect();
    match drew.iter().map(|it| it.shapes.len()).sum() {
        0 => None,
        1 => drew.iter().find(|it| !it.shapes.is_empty()).map(|it| it.name.clone()),
        n => Some(format!("{n} shapes")),
    }
}

/// Its verb, also when it came to nothing.
pub(crate) fn deed(did: &Did) -> &'static str {
    match did.what {
        _ if did.no.is_none() => did.verb(),
        What::Opened => "Couldn't open",
        What::Read => "Couldn't read",
        What::Looked => "Couldn't view",
        What::Drew => "Couldn't draw on",
        What::Showed => "Couldn't show",
        _ => did.verb(),
    }
}

/// The verb of its line, which is the same before it and after, and also when it came to nothing. What only ever stands there once
/// it is done keeps the word for that.
pub(crate) fn does(did: &Did) -> &'static str {
    match (did.what, did.drew.as_ref().map(|it| it.did)) {
        (What::Looked, _) => "Look at",
        (What::Found | What::Lacked, _) => "Look for",
        (What::Read, _) => "Read",
        (What::Ran | What::Errand, _) => "Work on",
        (What::Drew, None) => "Draw on",
        (What::Drew, Some(Drawn::Added)) => "Draw",
        (What::Drew, Some(Drawn::Changed)) | (What::Changed, _) => "Change",
        (What::Drew, Some(Drawn::Removed)) | (What::Removed, _) => "Remove",
        (What::Drew, Some(Drawn::Shown)) | (What::Showed, _) => "Show",
        (What::Told, _) => "Tell",
        (What::TookOver, _) => "Take over",
        (What::Asked, _) => "Ask",
        (What::Stopped, _) => "Stop",
        (What::Started, _) => "Start",
        (What::Opened, _) => "Open",
        (What::Took, _) => "Take",
        (What::Plan, _) => "Plan",
        (What::Closed, _) => "Close",
        (What::Set, _) => "Set",
        _ => did.verb(),
    }
}

/// Why something came to nothing, for the person. What the agent was told stands in the opened step.
pub(crate) fn why(did: &Did) -> Option<&'static str> {
    let no = did.no.as_deref().filter(|_| !did.found_nothing())?;
    let has = |all: &[&str]| all.iter().any(|it| no.contains(it));
    Some(match () {
        () if deed(did) == did.verb() => FAILED,
        () if has(&["agents only read", "is asked before"]) => "not allowed",
        () if has(&["did not answer in time"]) => "took too long",
        () if has(&["Nothing was drawn"]) => "invalid step",
        () if has(&["outside of your project", "in a folder of your project"]) => "outside the project",
        () if has(&["There is no", "not there", "is no address"]) => MISSING,
        () if has(&["http or https"]) => "not a web address",
        () if has(&["still open", "things here already", "things this turn"]) => "too many open",
        () if has(&["has ended"]) => "the turn had ended",
        () => "failed",
    })
}

/// It only looked for something, and that is not there. Nothing is broken by it, and nothing can put it right later.
pub(crate) fn missed(did: &Did) -> bool {
    matches!(did.what, What::Read | What::Looked) && why(did) == Some(MISSING)
}

/// What came of it, where that is worth a word.
pub(crate) fn became(did: &Did) -> &'static str {
    match did {
        it if it.found_nothing() => nova_model::tools::NOTHING,
        it if missed(it) => MISSING,
        it if it.sorted.is_some_and(|it| it.back) => TAKEN_BACK,
        it if it.drew.as_ref().is_some_and(|it| it.unseen) => UNSEEN,
        _ => "",
    }
}

/// Pages, files and terminals that were opened one after the other: "Opened Prices, Docs and 4 more".
pub(crate) fn opened(all: &[&Did]) -> String {
    let well: Vec<_> = all.iter().copied().filter(|it| it.no.is_none()).collect();
    let of = if well.is_empty() { all } else { &well };
    let mut names: Vec<String> = vec![];
    for name in of.iter().map(|it| in_short_of(it)) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    // One more name takes no more room than its number.
    if names.len() > 3 {
        let more = names.split_off(2).len();
        names.push(format!("{more} more"));
    }
    of.first().map_or_else(String::new, |it| format!("{} {}", deed(it), and(names)))
}

/// Several of a kind behind their verb: "6 files".
pub fn many_of(tool: &Tool, calls: &[&Call]) -> String {
    let targets: HashSet<_> = calls.iter().map(|call| &*call.target).collect();
    let n = calls.len();
    match tool {
        Tool::Read | Tool::Write => many(targets.len(), "file", "files"),
        Tool::Search => many(n, "time", "times"),
        Tool::Run => many(n, "command", "commands"),
        Tool::Web => many(n, "page", "pages"),
        Tool::Agent => many(n, "helper", "helpers"),
        Tool::Other(name) => of_tool(name).many(n),
    }
}

/// What a step is for, in the words of its agent. It stands there in place of the tool and what it was used on, which a
/// press shows.
pub fn purpose(call: &Call) -> Option<&str> {
    Some(&*call.why).filter(|why| !why.is_empty())
}

/// The lines that it changed. Those in the file of a drawing say nothing to a person.
pub fn lines_of(call: &Call) -> Option<nova_model::Changes> {
    call.changes.filter(|_| plugs::of(&call.target).is_none())
}

/// Calls of one kind: "ran 5 commands".
fn of_a_kind(tool: &Tool, calls: &[&Call], counts: bool) -> String {
    let verb = if *tool == Tool::Write { "changed".into() } else { verb(tool, CallState::Done).to_lowercase() };
    let all =
        calls.iter().filter_map(|it| lines_of(it)).fold([0, 0], |sum, it| [sum[0] + it.added, sum[1] + it.removed]);
    let figures = if counts && all != [0, 0] { format!(" {}", lines(all[0], all[1])) } else { String::new() };
    // "Searched, read 4 files", and not "searched 1 time" (99, #743).
    let many = if *tool == Tool::Search && calls.len() == 1 { String::new() } else { many_of(tool, calls) };
    format!("{verb} {many}{figures}").trim().into()
}

/// What was done with Nova's own tools, those with one verb: "worked on shop.html 3 times", "told Till and 2 more".
fn of_a_deed(all: &[&Did]) -> String {
    if all[0].what == What::Opened {
        let says = opened(all);
        return says[..1].to_lowercase() + &says[1..];
    }
    if all[0].what == What::Drew {
        return drew(all);
    }
    let there: Vec<_> = all.iter().copied().filter(|it| !missed(it)).collect();
    if there.is_empty() {
        let times = if all.len() > 1 { format!(" {} times", all.len()) } else { String::new() };
        return format!("looked for {GONE}{times}");
    }
    let all = &there[..];
    let mut names: Vec<_> = all.iter().map(|it| in_short_of(it)).collect();
    names.dedup();
    let more = match (names.len(), all.len()) {
        (1, 1) => String::new(),
        (1, times) => format!(" {times} times"),
        (names, _) => format!(" and {} more", names - 1),
    };
    format!("{} {}{more}", all[0].verb().trim_end_matches(':').to_lowercase(), names[0])
}

/// "drew 12 shapes on Launch". What was moved or taken away for that is not told beside it.
fn drew(all: &[&Did]) -> String {
    let well: Vec<_> = all.iter().copied().filter(|it| it.no.is_none()).collect();
    let is = |it: &&Did, how: Drawn| it.drew.as_ref().is_some_and(|it| it.did == how);
    let most = [Drawn::Added, Drawn::Changed, Drawn::Proposed, Drawn::Shown, Drawn::Removed]
        .into_iter()
        .map(|how| well.iter().copied().filter(|it| is(it, how)).collect::<Vec<_>>())
        .find(|it| !it.is_empty());
    let of = most.as_deref().unwrap_or(if well.is_empty() { all } else { &well });
    let mut names: Vec<_> = of.iter().map(|it| &*it.name).collect();
    names.sort_unstable();
    names.dedup();
    let more = if names.len() > 1 { format!(" and {} more", names.len() - 1) } else { String::new() };
    let what = shapes(of).map(|it| format!("{it} on ")).unwrap_or_default();
    let verb = if what.is_empty() && !well.is_empty() { "drew on" } else { deed(of[0]) };
    let unseen = well.iter().filter_map(|it| it.drew.as_ref()).any(|it| it.unseen);
    let unseen = if unseen { format!(", {UNSEEN}") } else { String::new() };
    format!("{} {what}{}{more}{unseen}", verb.to_lowercase(), of[0].name)
}

/// Work in one sentence, each kind where it came first: "Read 6 files, ran 31 commands, changed 2 files". One thing alone
/// says its name. `counts`: with the lines that were changed.
pub fn activity<'a>(items: impl Iterator<Item = &'a Item>, counts: bool) -> String {
    let mut calls: Vec<(&Tool, Vec<&Call>)> = vec![];
    let mut deeds: Vec<(What, Vec<&Did>)> = vec![];
    // Whether it is a call, and which of them.
    let mut order: Vec<(bool, usize)> = vec![];
    let (mut refused, mut kept): (Vec<&Call>, Vec<&Call>) = (vec![], vec![]);
    let mut alone = THOUGHT;
    for item in items {
        match &item.body {
            Body::Compacted(_) => alone = COMPACTED,
            // What it did in its place says the rest.
            Body::Call(it) if it.is_in_nova() => kept.push(it),
            Body::Call(it) if it.is_refused() => refused.push(it),
            Body::Call(it) => match calls.iter_mut().find(|had| is_same(had.0, &it.tool)) {
                Some(had) => had.1.push(it),
                None => {
                    order.push((true, calls.len()));
                    calls.push((&it.tool, vec![it]));
                }
            },
            Body::Did(it) => match deeds.iter_mut().find(|had| had.0 == it.what) {
                Some(had) => had.1.push(it),
                None => {
                    order.push((false, deeds.len()));
                    deeds.push((it.what, vec![it]));
                }
            },
            _ => {}
        }
    }
    let kept = kept.first().filter(|_| calls.is_empty() && deeds.is_empty() && refused.is_empty());
    if let Some(call) = kept {
        return line(call);
    }
    let mut each = calls.iter().flat_map(|it| &it.1).copied().chain(refused.iter().copied());
    if let (Some(call), None, true) = (each.next(), each.next(), deeds.is_empty()) {
        return line(call);
    }
    let mut parts: Vec<_> = order
        .iter()
        .map(|(call, at)| if *call { of_a_kind(calls[*at].0, &calls[*at].1, counts) } else { of_a_deed(&deeds[*at].1) })
        .collect();
    parts.extend((!refused.is_empty()).then(|| format!("{} not allowed", refused.len())));
    if parts.is_empty() { alone.into() } else { capital(&parts.join(", ")) }
}

/// What a program calls the plan, for the person: "max" is "Max".
pub(crate) fn paid_plan(name: &str) -> String {
    capital(&name.replace('_', " "))
}

/// The same of what is out of sight, so it says as well how much of it failed.
pub fn work<'a>(items: impl Iterator<Item = &'a Item> + Clone) -> String {
    let calls = items.clone().filter_map(|i| if let Body::Call(call) = &i.body { Some(call) } else { None });
    let failed = calls.clone().filter(|it| it.state == CallState::Failed).count();
    match (failed, calls.count()) {
        (0, _) => activity(items, false),
        (_, 1) => format!("{}, {FAILED}", activity(items, false)),
        _ => format!("{}, {failed} {FAILED}", activity(items, false)),
    }
}

/// Uppercase the first letter and leave the rest unchanged.
pub fn capital(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// Why a turn ended, when that is worth a line: what `outcome` says is not said again.
pub fn end(why: &Why, now: Ms, ahead: Ms) -> Option<String> {
    Some(match why {
        Why::Done => return None,
        Why::Stopped | Why::CutOff => String::new(),
        Why::Failed(words) => words.clone(),
        Why::Limit { until: Some(until) } if *until > now => {
            format!("Plan limit reached. {}", opens(*until, now, ahead))
        }
        Why::Limit { until: Some(_) } => "Plan limit reached.".into(),
        Why::Limit { until: None } => "Plan limit reached.".into(),
    })
}

/// Whether the person's system counts the hours twice up to twelve.
static HALVES: AtomicBool = AtomicBool::new(false);

/// Said once, when the program begins.
pub fn in_halves(on: bool) {
    HALVES.store(on, Relaxed);
}

/// The hour and the minute of a time at the wall, as the system of the person writes them: "17:30", or "5:30 PM" and "9 AM".
pub fn hour(wall: Ms) -> String {
    hour_as(wall, HALVES.load(Relaxed))
}

fn hour_as(wall: Ms, halves: bool) -> String {
    let (h, m) = (wall.rem_euclid(24 * HOUR) / HOUR, wall.rem_euclid(HOUR) / 60_000);
    let half = if h < 12 { "AM" } else { "PM" };
    match (halves, (h + 11) % 12 + 1) {
        (false, _) => format!("{h}:{m:02}"),
        (true, h) if m == 0 => format!("{h} {half}"),
        (true, h) => format!("{h}:{m:02} {half}"),
    }
}

/// When a routine is due, with its times written like that: "Every day at 9:00 and 17:00".
pub fn due(when: &nova_model::routines::When) -> String {
    capital(&when.told(&|minute| hour(Ms::from(minute) * 60_000)))
}

/// When it comes next: "Today at 17:00", "Tomorrow at 9:00", "Monday at 9:00", "3 March at 9:00".
pub fn comes(at: Ms, now: Ms, ahead: Ms) -> String {
    let (wall, day) = (at + ahead, 24 * HOUR);
    let days = wall.div_euclid(day);
    let name = match days - (now + ahead).div_euclid(day) {
        ..=0 => "Today".into(),
        1 => "Tomorrow".into(),
        2..=6 => crate::usage::weekday(days).to_owned(),
        _ => crate::usage::date(days),
    };
    format!("{name} at {}", hour(wall))
}

/// A day that was, as one says it: "today", "on Tuesday", "on 3 December", and with the year when it was another one.
pub fn on_day(at: Ms, now: Ms, ahead: Ms) -> String {
    let [day, today] = [at, now].map(|it| (it + ahead).div_euclid(24 * HOUR));
    match today - day {
        ..=0 => "today".into(),
        1 => "yesterday".into(),
        2..=6 => format!("on {}", weekday(day)),
        _ => format!("on {}", crate::usage::dated(day, today)),
    }
}

/// How long ago it was as long as that is hours, and then the day.
pub fn used_ago(at: Ms, now: Ms, ahead: Ms) -> String {
    let many = |n: Ms, what: &str| format!("{n} {what}{} ago", if n == 1 { "" } else { "s" });
    match (now - at) / 60_000 {
        ..=0 => "just now".into(),
        m @ 1..60 => many(m, "minute"),
        m @ 60..1_440 => many(m / 60, "hour"),
        // A whole day ago it was yesterday at the latest.
        _ => on_day(at, now, ahead),
    }
}

/// The hour, which one can plan with, and of what is days away the days.
fn when(until: Ms, now: Ms, ahead: Ms) -> String {
    let (wall, day) = (until + ahead, 24 * HOUR);
    let time = hour(wall);
    match wall.div_euclid(day) - (now + ahead).div_euclid(day) {
        0 => format!("at {time}"),
        1 => format!("tomorrow at {time}"),
        days => format!("in {days} days"),
    }
}

/// When a plan goes on.
pub fn opens(until: Ms, now: Ms, ahead: Ms) -> String {
    if until <= now { "It has reset.".into() } else { format!("Resets {}.", when(until, now, ahead)) }
}

/// The way on that a session has at the limit of its plan. The computer calls it so and does not know the hour of who reads it.
pub const GO_ON_THEN: &str = "Go on then";

pub fn goes_on_when(until: Ms, now: Ms, ahead: Ms) -> String {
    if until <= now { "Resume now".into() } else { format!("Resume {}", when(until, now, ahead)) }
}

/// Once that was pressed.
pub fn goes_on_itself(until: Ms, now: Ms, ahead: Ms) -> String {
    if until <= now { "Resuming".into() } else { format!("Resumes automatically {}", when(until, now, ahead)) }
}

/// The same right under a line that says the hour.
pub const THEN_BY_ITSELF: &str = "Resumes automatically";

/// Takes that back.
pub const DO_NOT: &str = "Cancel";

/// Over a message that waits for that, and goes by itself then.
pub fn plan_opens(until: Ms, now: Ms, ahead: Ms) -> String {
    let says = opens(until, now, ahead);
    // A narrow window has room for this and "Switch account", and the hour stands at the end.
    // Then it is tried, and tried again when it was refused all the same.
    if until - now < 60_000 {
        "Limit resets soon".into()
    } else {
        says.replacen("Resets", "Limit resets", 1).trim_end_matches('.').to_owned()
    }
}

pub const SWITCH_NOW: &str = "Switch now";

/// Under a message for somebody else than the one at work.
pub fn answers_next(name: &str) -> String {
    format!("{} replies next", name.trim_end())
}

/// Under a message that the agent has or gets at once: it reads between two steps.
pub const READS_SOON: &str = "Sends after this step";
/// Beside a message that waits for a command, whose name can be as long as a page.
pub const AFTER_STEP: &str = "After this step";
/// Its agent has it, and has not read it yet. One word for that, and none once it was read.
pub const SENT: &str = "Sent";
/// Under one that was said into the work, once it is read.
pub const STEERED: &str = "Added to this turn";
/// What that is.
pub const WHAT_STEERED: &str = "The agent read this while working";
/// In the "+" of the box, while one works that would take it at once.
pub const SEND_LATER: &str = "Send when the agent is done";
/// What "Send now" does.
pub const WHAT_NOW: &str = "Interrupts the agent and sends this now";
/// Under one that this command keeps it from.
pub fn reads_after(command: &str) -> String {
    format!("Sends after {command}")
}

/// Under one for an agent that hears nothing while it works, and in its box before one sends.
pub const READS_DONE: &str = "Sends when the agent is done";
/// Somebody wanted a message back a moment too late.
pub const HAS_READ: &str = "The agent has already read this.";
/// It was read while the person changed it, and the changed words stand in the box.
pub const WAS_READ: &str = "The agent has already read it. Your edit is in the message box.";
/// The same when that window is gone: they stand in the list of what waits.
pub const CHANGED_LATE: &str = "Edited, not sent";
pub const WAS_REMOVED: &str = "It was removed on another device. Your edit is in the message box.";
pub const NOT_KEPT: &str = "It's being edited on another device. Your text is in the message box.";
pub const ONE_AT_A_TIME: &str = "Finish editing the other queued message first.";
/// Nobody has it yet.
pub const QUEUED: &str = "Queued";
pub const WAITS_FOR_YOU: &str = "Paused while you edit";
pub const CHANGED_ELSEWHERE: &str = "Being edited on another computer";
/// In a window that was closed, or a computer that went to sleep.
pub const WERE_CHANGING: &str = "You were editing this";
/// Its agent can neither give a message back nor leave it out: under the pointer.
pub const TOO_LATE: &str = "Too late to edit";

/// The person wanted a message back that this one had and could not give back.
pub fn left_out(name: &str) -> String {
    format!("{name} was told to ignore it")
}

/// The same where nobody knows its name.
pub const LEFT_OUT: &str = "The agent was told to ignore it";

/// What stands under a message that is not simply sent.
pub fn sent(sent: Sent) -> Option<&'static str> {
    match sent {
        Sent::Starting | Sent::Taken => None,
        Sent::Waiting => Some("Queued"),
        Sent::Unsure => Some("May not have been sent"),
        Sent::NotSent => Some("Not sent"),
        Sent::TakenBack => Some("Canceled"),
    }
}

/// `away`: who is.
pub fn no_stop(away: &str) -> String {
    format!("Can't stop it. {away}.")
}

/// The same of what would have begun there.
pub fn no_start(away: &str) -> String {
    format!("Can't start it. {away}.")
}

/// The same of what counts only at once.
pub fn no_change(away: &str) -> String {
    format!("Nothing changed. {away}.")
}

/// "Do it now" came too late for these.
pub fn changed_meanwhile(did: &[String]) -> String {
    match did {
        [one] => format!("Something changed in the meantime. Not done: {one}"),
        all => format!("Something changed in the meantime. {} actions weren't done", all.len()),
    }
}

/// Presses that did not go. `left`: one of them did, and no answer came.
pub fn presses_missed<'a>(did: impl Iterator<Item = &'a str>, left: bool) -> String {
    let did: Vec<_> = did.collect();
    match (&did[..], left) {
        ([one], false) => format!("Not sent: {one}"),
        ([one], true) => format!("No response: {one}"),
        (all, false) => format!("{} actions weren't sent", all.len()),
        (all, true) => format!("No response to {} actions", all.len()),
    }
}

/// `is`: "is away", or that it does not answer.
pub fn lost(computer: &str, is: &str) -> String {
    format!("{} {is}. Continues when it's back online", or_computer(computer))
}

/// Behind the name of a computer from which nothing comes. Away is only one that said so, or that is known to be.
pub fn is_gone(silent: bool) -> &'static str {
    if silent { "isn't responding" } else { "is offline" }
}

/// Under a message that waits: this command runs before it.
pub fn waits_behind(command: &str) -> String {
    format!("Waiting for {command}")
}

pub fn waits_for(computer: &str) -> String {
    format!("Sends when {} is back online", or_computer(computer))
}

/// Above the box: other words were typed there.
pub fn typed_on(device: &str, here_too: bool) -> String {
    let device = if device.is_empty() { "another device" } else { device };
    if here_too { format!("Also edited on {device}") } else { format!("Edited on {device}") }
}

pub fn not_sent(why: &str) -> String {
    format!("Not sent. {why}")
}

pub const AWAY: &str = "Offline";
/// What that means, and the same as short as it stands at the box.
pub const GOES_LATER: &str = "Messages will be sent when it's back online";

/// Behind that, when it was seen so long ago.
pub fn last_seen(ms: Ms) -> String {
    if ms < 60_000 { String::new() } else { format!(", last seen {} ago", span(ms)) }
}

/// The line for helpers whose session cannot be seen now, on the one computer that can have it. Short, as it stands in the list
/// beside how many need the person.
pub fn unseen_helpers(computer: Option<&str>) -> String {
    computer.map_or(HELPERS.into(), |it| format!("{HELPERS} for {it}"))
}

/// Under the pointer there.
pub const HELP_UNSEEN: &str = "The sessions they help can't be seen right now";

/// The same by itself, with the Nova that it had then.
pub fn last_had(ms: Ms, version: &str) -> String {
    let when = if ms < 60_000 { "just now".into() } else { format!("{} ago", span(ms)) };
    let with = if version.is_empty() { String::new() } else { format!(", with Nova {version}") };
    format!("Last seen {when}{with}")
}

pub fn or_computer(name: &str) -> &str {
    if name.is_empty() { "the computer" } else { name }
}

/// Several names in one sentence.
pub fn and(mut all: Vec<String>) -> String {
    match all.pop() {
        Some(last) if !all.is_empty() => format!("{} and {last}", all.join(", ")),
        last => last.unwrap_or_default(),
    }
}

/// The same for a choice.
pub fn or(mut all: Vec<String>) -> String {
    match all.pop() {
        Some(last) if !all.is_empty() => format!("{} or {last}", all.join(", ")),
        last => last.unwrap_or_default(),
    }
}

/// So many steps of a plan that rests.
pub fn left(steps: usize) -> String {
    if steps == 1 { "1 step left".into() } else { format!("{steps} steps left") }
}

pub fn done(steps: usize) -> String {
    format!("{steps} done")
}

pub fn plan(done: usize, all: usize) -> String {
    format!("{done} of {all}")
}

pub use crate::usage::weekday;

/// What Nova closed or settled and nobody pressed, and on which day. `ahead`: how far the clock at the wall is.
pub fn by_itself(at: Ms, now: Ms, ahead: Ms) -> String {
    format!("{BY_ITSELF}, {}", day_alone(at, now, ahead))
}
pub const BY_ITSELF: &str = "automatically";

/// The day alone, as short as one says it.
pub fn day_alone(at: Ms, now: Ms, ahead: Ms) -> String {
    let day = |at| crate::table::day_of(at, ahead);
    match day(now) - day(at) {
        ..=0 => "today".into(),
        1 => "yesterday".into(),
        2..=6 => weekday(day(at)).into(),
        _ => crate::usage::date(day(at)),
    }
}

/// The same with the month first: "December 23".
pub fn month_first(at: Ms, now: Ms, ahead: Ms) -> String {
    let said = day_alone(at, now, ahead);
    said.split_once(' ').map_or(said.clone(), |(day, month)| format!("{month} {day}"))
}

/// How long ago, as short as it can be said.
pub fn ago(ms: Ms) -> String {
    if ms < 60_000 { "now".into() } else { span(ms) }
}

/// What stands at the end of a group: how many of them wait for the person and how many failed, else how many are in it.
pub fn in_group(asks: u32, failed: u32, count: u32) -> String {
    match (need_you(asks), fell(failed)) {
        (asks, failed) if asks.is_empty() && failed.is_empty() => count.to_string(),
        (asks, failed) if asks.is_empty() || failed.is_empty() => asks + &failed,
        (asks, failed) => format!("{asks}, {failed}"),
    }
}

/// Nothing when nobody does.
pub fn need_you(asks: u32) -> String {
    match asks {
        0 => String::new(),
        1 => "1 needs you".into(),
        _ => format!("{asks} need you"),
    }
}

/// Nothing when none did.
pub fn fell(failed: u32) -> String {
    if failed == 0 { String::new() } else { format!("{failed} {FAILED}") }
}

/// How long something takes or took, in words for a sentence.
pub fn minutes(ms: Ms) -> String {
    match ms / 60_000 {
        0 => format!("{} s", (ms / 1_000).max(1)),
        m @ 1..60 => format!("{m} min"),
        m if m < 48 * 60 => format!("{} h", m / 60),
        m => format!("{} days", m / (24 * 60)),
    }
}

/// What is asked before a session is deleted, and whether what it changed in its copy can be applied first.
pub fn deletes(it: &Thing, project: &str) -> (String, bool) {
    let gone = format!("This permanently deletes {} and all its messages.", it.name);
    let Some(copy) = it.copy.as_ref().filter(|copy| copy.there()) else {
        return (format!("{gone} Your files are kept."), false);
    };
    let count = copy.changed as usize + copy.left.len();
    let what = match count {
        // Nobody has counted yet what it does just now.
        _ if it.busy() => format!("Its changes were not applied to {project}. They will be deleted too."),
        0 => "Your files are kept.".into(),
        1 => format!("1 changed file was not applied to {project}. It will be deleted too."),
        _ => format!("{count} changed files were not applied to {project}. They will be deleted too."),
    };
    (format!("{gone} {what}"), !it.busy() && copy.is == Copying::There && copy.changed > 0)
}

/// What waits in the copy of a helper or came of it. Nothing while there is nothing that a person needs to know.
pub fn copied(it: &Copied, works: bool, no_env: bool) -> String {
    if let Copying::Goes(_) = it.is {
        return "applying to the project".into();
    } else if it.is == Copying::Returns {
        return "removing from the project".into();
    } else if works && it.back.is_some() {
        return "resolving a conflict".into();
    } else if let Some(why) = &it.stuck {
        return why.clone();
    }
    let files = many(it.changed as usize, "file", "files");
    let what = match (it.changed, it.taken) {
        (1.., Some(_)) => format!("{files} applied"),
        (1.., None) => format!("{files} changed"),
        (0, Some(_)) => "applied".into(),
        (0, None) => String::new(),
    };
    let left = match &it.left[..] {
        [] => String::new(),
        [one] => format!("{one} is only in its copy"),
        [one, more @ ..] => format!("{one} and {} more are only in its copy", more.len()),
    };
    let large = if it.there() && it.size > LARGE { size(it.size) } else { String::new() };
    let env = if no_env { "the project's .env is missing".into() } else { String::new() };
    [what, left, large, env].into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(", ")
}

/// A copy that takes more than this says so.
const LARGE: u64 = 500_000_000;

/// What else there is to know of a copy, for who points at it.
pub fn copy_told(it: &Copied) -> String {
    if !it.there() {
        return "Undo removes the changes from the project and keeps them in a copy.".into();
    }
    let env = if it.no_env { " It doesn't include the project's .env." } else { "" };
    let left = if it.left.is_empty() { String::new() } else { format!(" Only in this copy: {}.", it.left.join(", ")) };
    format!("In a separate copy of the project, {}.{env}{left}", size(it.size))
}

/// How much something takes on the disk.
pub fn size(bytes: u64) -> String {
    match bytes as f64 / 1e6 {
        it if it < 1.0 => "under 1 MB".into(),
        it if it < 999.5 => format!("{it:.0} MB"),
        it => format!("{:.1} GB", it / 1e3),
    }
}

/// How large a file is.
pub fn file_size(bytes: u64) -> String {
    match bytes {
        1 => "1 byte".into(),
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} KB", bytes / 1_000),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

/// How long work goes on or went on, everywhere in the same words: "9 s", "1 min 5 s", "14 min", "1 h", "1 h 2 min". From ten
/// minutes on nobody counts the seconds.
pub fn counts(ms: Ms) -> String {
    match ms.max(0) / 1_000 {
        s @ 0..60 => format!("{s} s"),
        s @ 60..600 if s % 60 > 0 => format!("{} min {} s", s / 60, s % 60),
        s @ 60..3_600 => format!("{} min", s / 60),
        s if s % 3_600 < 60 => format!("{} h", s / 3_600),
        s => format!("{} h {} min", s / 3_600, s / 60 % 60),
    }
}

/// Who met, for the narrow place in a line, and of all of them for a sentence.
pub fn met_short(who: &[String]) -> Option<String> {
    Some(match who {
        [] => return None,
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [one, rest @ ..] => format!("{one} and {} more", rest.len()),
    })
}

/// So many names a sentence has.
const NAMES: usize = 8;

pub fn met(who: &[String]) -> String {
    let mut all: Vec<_> = who.iter().take(NAMES).cloned().collect();
    if who.len() > NAMES {
        all.push(format!("{} more", who.len() - NAMES));
    }
    and(all)
}

/// How long a meeting took, or how far it came. Nothing: nobody wrote that down.
pub fn took_a_meeting(it: &Met) -> Option<String> {
    match (it.broke, it.long.and_then(took)) {
        (false, long) => long,
        (true, None) => Some("Cut short".into()),
        (true, Some(long)) => Some(format!("Cut short after {long}")),
    }
}

/// So long one waits for the next sign of a helper before one is told that there was none.
pub const QUIET: Ms = nova_model::SILENT;

/// Beside what a helper does: nothing while something came of it lately. A step can take its time, and between two of
/// them nobody knows what its model does.
pub fn quiet(ms: Ms) -> String {
    if ms < QUIET { String::new() } else { format!("No activity for {}", minutes(ms)) }
}

/// The same behind a step that goes on.
pub fn runs_for(ms: Ms) -> String {
    if ms < QUIET { String::new() } else { format!(" for {}", minutes(ms)) }
}

/// Where the signs beside it say of whom.
pub fn at_work_now(count: usize) -> String {
    format!("{count} working")
}

/// While one of them is at work. How many they are is said over the box.
pub fn were_sent(count: usize) -> String {
    if count == 1 { "Started a helper".into() } else { "Started helpers".into() }
}

/// "5 helpers done, 12 min", or "3 of 5 helpers done, 1 failed, 1 stopped, 12 min". Less than a second is no time that anybody asks for.
pub fn helped(ends: Ends, took: Ms) -> String {
    std::iter::once(ends.helped()).chain(ends.rest()).chain(took_them(took)).collect::<Vec<_>>().join(", ")
}

/// The same as `took`, at the end of a line.
pub fn took_them(took: Ms) -> Option<String> {
    (took >= 1000).then(|| clock(took))
}

/// How many of those who help came to their end, failed, or were stopped: three things, called the same wherever they stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Ends {
    pub all: usize,
    /// They work no more, whatever came of it.
    pub over: usize,
    pub failed: usize,
    pub stopped: usize,
    /// They did not get to their end, and that is decided.
    pub aside: usize,
}

impl Ends {
    /// Each with whether it works no more.
    pub fn of(all: impl Iterator<Item = (Fares, bool)>) -> Self {
        all.fold(Self::default(), |sum, (it, over)| sum.with(it, over))
    }

    fn with(self, it: Fares, over: bool) -> Self {
        Self {
            all: self.all + 1,
            over: self.over + usize::from(over),
            failed: self.failed + usize::from(over && it == Fares::Stopped { failed: true }),
            stopped: self.stopped + usize::from(over && it == Fares::Stopped { failed: false }),
            aside: self.aside + usize::from(over && it == Fares::Aside),
        }
    }

    pub fn helpers(all: &[Helper]) -> Self {
        Self::of(all.iter().map(|it| (it.fares(Ms::MIN), it.took.is_some())))
    }

    pub fn done(self) -> usize {
        self.over - self.failed - self.stopped - self.aside
    }

    /// "5 of 8 done"
    pub fn says(self) -> String {
        format!("{} of {} done", self.done(), self.all)
    }

    /// "5 helpers done", "3 of 5 helpers done"
    pub fn helped(self) -> String {
        let of = if self.done() < self.all { format!("{} of ", self.done()) } else { String::new() };
        format!("{of}{} done", many(self.all, "helper", "helpers"))
    }

    /// The same of what Nova gave away: "2 tasks done", "1 of 2 tasks done"
    pub fn tasks(self) -> String {
        let of = if self.done() < self.all { format!("{} of ", self.done()) } else { String::new() };
        format!("{of}{} done", many(self.all, "task", "tasks"))
    }

    /// "1 failed"
    pub fn broke(self) -> Option<String> {
        (self.failed > 0).then(|| format!("{} {FAILED}", self.failed))
    }

    /// "1 stopped"
    pub fn halted(self) -> Option<String> {
        (self.stopped > 0).then(|| format!("{} {HALTED}", self.stopped))
    }

    /// "1 set aside"
    fn put_aside(self) -> Option<String> {
        (self.aside > 0).then(|| format!("{} {PUT_ASIDE}", self.aside))
    }

    pub fn rest(self) -> impl Iterator<Item = String> {
        self.broke().into_iter().chain(self.halted()).chain(self.put_aside())
    }
}

/// How those who help stand, each counted once. Every head over them has its words from here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Stand {
    pub needs: usize,
    pub works: usize,
    /// They wait for a place, so nobody is at work on theirs.
    pub waits: usize,
    done: usize,
    pub ends: Ends,
}

impl Stand {
    /// Each with whether it works no more.
    pub fn of(all: impl Iterator<Item = (Fares, bool)>) -> Self {
        all.fold(Self::default(), |mut sum, (it, over)| {
            match it {
                Fares::Needs => sum.needs += 1,
                Fares::Works | Fares::Quiet => sum.works += 1,
                Fares::Waits => sum.waits += 1,
                Fares::Done => sum.done += 1,
                Fares::Stopped { .. } | Fares::Aside => {}
            }
            sum.ends = sum.ends.with(it, over);
            sum
        })
    }

    pub fn helpers(all: &[Helper], now: Ms) -> Self {
        Self::of(all.iter().map(|it| (it.fares(now), it.took.is_some())))
    }

    /// Nobody works any more.
    pub fn over(self) -> bool {
        self.ends.over == self.ends.all
    }

    /// "1 needs you"
    pub fn asks(self) -> Option<String> {
        (self.needs > 0).then(|| format!("{} {}", self.needs, if self.needs == 1 { "needs you" } else { "need you" }))
    }

    /// And the others: "1 failed, 2 at work, 2 wait", and when it is over "1 failed, 14 min".
    pub fn rest(self, took: Ms) -> String {
        let count = |n: usize, what: &str| (n > 0).then(|| format!("{n} {what}"));
        let goes = [count(self.works, "working"), count(self.waits, "waiting"), count(self.done, "done")];
        let goes = goes.into_iter().flatten().filter(|_| !self.over());
        let took = took_them(took).filter(|_| self.over());
        let over = self.ends.halted().into_iter().chain(self.ends.put_aside());
        self.ends.broke().into_iter().chain(goes).chain(over).chain(took).collect::<Vec<_>>().join(", ")
    }
}

/// All who help in two words: "1 needs you", "3 at work", and when nobody works any more what became of most of them.
pub fn in_short(all: &[Helper]) -> String {
    let (ends, needs) = (Ends::helpers(all), all.iter().filter(|it| it.asks).count());
    let waits = all.iter().filter(|it| it.took.is_none() && it.fares(Ms::MIN) == Fares::Waits).count();
    match (needs, ends.all - ends.over) {
        (1, _) => "1 needs you".into(),
        (2.., _) => format!("{needs} need you"),
        (_, works @ 1..) if works > waits => at_work_now(works - waits),
        (_, 1) => "1 waiting".into(),
        (_, 2..) => format!("{waits} waiting"),
        _ if ends.done() > 0 => format!("{} done", ends.done()),
        _ => ends.rest().next().unwrap_or_default(),
    }
}

/// "3 helpers at work"
pub fn at_work(helpers: usize) -> String {
    format!("{} working", many(helpers, "helper", "helpers"))
}

/// "Waits for Schema", "Waits for 2 helpers", and before that who needs the person.
pub fn waits_for_help(all: &[Helper]) -> String {
    let needs: Vec<_> = all.iter().filter(|it| it.asks).collect();
    match (&needs[..], all) {
        ([one], _) => format!("{} needs you", one.does),
        ([_, ..], _) => format!("{} helpers need you", needs.len()),
        ([], [one]) => waits_for_it(&one.does),
        _ => waits_for_it(&format!("{} helpers", all.len())),
    }
}

/// Who helps a session that was stopped: nobody waits for them.
pub fn help_goes_on(all: &[Helper]) -> String {
    match all {
        _ if all.iter().any(|it| it.asks) => waits_for_help(all),
        [one] => format!("{} is still running", one.does),
        _ => format!("{} helpers are still running", all.len()),
    }
}

/// Ends them.
pub fn stop_them(many: usize) -> &'static str {
    if many == 1 { "Stop it" } else { "Stop them" }
}

pub fn waits_for_it(it: &str) -> String {
    format!("Waiting for {it}")
}

/// The first of these words alone, for the end of a line: "48 s", "5 min", "3 h".
pub fn clock(ms: Ms) -> String {
    if ms < 60_000 { counts(ms) } else { span(ms) }
}

/// Beside a question to another agent. In the first moments nobody waits for it yet.
pub fn no_answer(ms: Ms) -> String {
    if ms < 5_000 { "No answer yet".into() } else { format!("No answer yet, {}", clock(ms)) }
}

/// How far into a piece of work, as a clock says it: "1:05", "2:01:05".
pub fn into_it(ms: Ms) -> String {
    let s = ms.max(0) / 1_000;
    if s < 3_600 {
        format!("{}:{:02}", s / 60, s % 60)
    } else {
        format!("{}:{:02}:{:02}", s / 3_600, s / 60 % 60, s % 60)
    }
}

/// How old numbers are that one looks at. New ones say nothing.
pub fn said(ms: Ms) -> String {
    if ms < 60_000 { String::new() } else { passed(ms) }
}

/// From then on numbers are old.
pub const OLD: Ms = 5 * 60_000;

/// Beside the name of a plan: how old its numbers are, once they are, and else the plan itself.
pub fn aged(ms: Ms, plan: &str) -> String {
    if ms < OLD { plan.into() } else { passed(ms) }
}

/// A computer that is silent, by how long. Mostly it sleeps, and from here nobody can tell whether it is off.
pub fn silent(ms: Ms) -> String {
    format!("not responding{}", last_seen(ms))
}

/// So long before its end the hour of a limit says enough.
pub const SOON: Ms = 24 * 60 * 60_000;

/// At the end of a row that stands at a limit. `ms`: so long is it over, and less than nothing before.
pub fn limit(ms: Ms, until: &str) -> String {
    if (-SOON..0).contains(&ms) { until.into() } else { sign(Sign::Limit).into() }
}

/// How long ago, for somebody who comes back.
pub fn passed(ms: Ms) -> String {
    if ms < 60_000 { "just now".into() } else { format!("{} ago", minutes(ms)) }
}

/// How long it is from a moment until now, or from now until that.
pub fn between(ms: Ms) -> String {
    if ms.abs() < 60_000 { "a moment".into() } else { minutes(ms.abs()) }
}

fn span(ms: Ms) -> String {
    match ms / 60_000 {
        m @ 0..60 => format!("{} min", m.max(1)),
        m @ 60..1_440 => format!("{} h", m / 60),
        m @ 1_440..525_600 => format!("{} d", m / 1_440),
        m => format!("{} y", m / 525_600),
    }
}

/// Lines that came and went: "+9 -3". What there is none of is not said.
pub fn lines(added: u32, removed: u32) -> String {
    match (added, removed) {
        (added, 0) => format!("+{added}"),
        (0, removed) => format!("-{removed}"),
        (added, removed) => format!("+{added} -{removed}"),
    }
}

/// What stands under a turn that is over, or in Nova's own talk in the place of all it did before.
pub fn worked(took: Ms) -> String {
    format!("Worked for {}", counts(took.max(1_000)))
}

/// Behind the files of a plan, of those beside them: Nova cannot tell whose they are.
pub fn unsure(files: usize) -> String {
    format!("and {} that may have been changed by others", many(files, "file", "files"))
}

/// What a whole plan was: "6 steps in 14 min, 2 by helpers".
pub fn through(it: &nova_model::Through) -> String {
    let helpers = if it.helpers > 0 { format!(", {} by helpers", it.helpers) } else { String::new() };
    format!("{} in {}{helpers}", many(it.steps as usize, "step", "steps"), counts(it.took.max(1_000)))
}

/// The same however it ended. `fails`: the last run of its tests did. `took`: nothing where another line says it already.
pub fn outcome(why: &Why, took: Option<Ms>, fails: bool) -> Option<(End, String)> {
    let after = |says: &str| took.map_or_else(|| says.into(), |it| format!("{says} after {}", counts(it.max(1_000))));
    Some(match why {
        Why::Done if fails => (End::Wrong, after("Ended")),
        Why::Done => (End::Done, took.map_or_else(|| DONE.into(), |it| format!("{DONE} in {}", counts(it.max(1_000))))),
        Why::Stopped => (End::Stopped, after("Stopped")),
        Why::CutOff => (End::Stopped, after("Interrupted")),
        Why::Failed(_) => (End::Failed, after("Failed")),
        // When it is open again says more than how long it went.
        Why::Limit { .. } => return None,
    })
}

/// Beside a step of a plan that runs again: "once before". Nothing: it is the first time.
pub fn before(times: u32) -> Option<String> {
    Some(match times {
        0 => return None,
        1 => "once before".into(),
        n => format!("{n} times before"),
    })
}

/// The same of one that did a step of a plan and said that it could not.
pub fn gave_up(took: Option<Ms>) -> (End, String) {
    let after = took.map(|it| format!(" after {}", counts(it.max(1_000)))).unwrap_or_default();
    (End::Failed, format!("Stopped{after}"))
}

/// What came of one time that something happened by itself.
pub fn came(came: &Came) -> String {
    match came {
        Came::Runs => "Running".into(),
        Came::Done(said) if said.is_empty() => "Nothing to report".into(),
        Came::Done(said) => plain_line(said),
        Came::Wrong(why) => format!("Failed: {}", first_line(why)),
        Came::Stopped => "Stopped".into(),
        Came::LeftOut { why, times: 1 } => format!("Skipped: {}", first_line(why)),
        Came::LeftOut { why, times } => format!("Skipped {times} times: {}", first_line(why)),
    }
}

/// How long one run worked and what it cost, as far as that is known: "38 s, $0.02".
pub fn run_took(it: &Run) -> String {
    [it.took.and_then(took), it.cost.filter(|it| *it > 0).map(dollars)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
}

/// At a sign, where two digits would cover what they stand on.
pub fn few(count: usize) -> String {
    if count > 9 { "9+".into() } else { count.to_string() }
}

/// How long something took. Under a second nobody waited, so nothing is said.
pub fn took(ms: Ms) -> Option<String> {
    (ms >= 1_000).then(|| counts(ms))
}

pub fn effort(id: &str) -> String {
    capital(if id == "xhigh" { "extra" } else { id })
}

/// Of these computers only names and last lines are found.
pub fn not_searched(gone: &str) -> String {
    format!("{gone} Only its session names and last lines are searched.")
}

/// Why something that was sent is not in the list. `old`: these computers cannot say what was sent.
pub fn of_sent(sorting: bool, old: Vec<String>) -> Option<String> {
    let has = if old.len() == 1 { "has" } else { "have" };
    let old = (!old.is_empty())
        .then(|| format!("{} {has} an older version of Nova. Emails sent there aren't shown.", and(old)));
    let sorting = sorting.then(|| "Still sorting older emails.".to_owned());
    let all: Vec<_> = sorting.into_iter().chain(old).collect();
    (!all.is_empty()).then(|| all.join(" "))
}

/// `silent`: these do not answer, and nobody knows why.
pub fn are_away(away: Vec<String>, silent: Vec<String>) -> Option<String> {
    let says = |all: Vec<String>, one: &str, many: &str| {
        let how = if all.len() == 1 { one } else { many };
        (!all.is_empty()).then(|| format!("{} {how}.", and(all)))
    };
    let silent = says(silent, "isn't responding", "aren't responding");
    let all: Vec<_> = says(away, "is offline", "are offline").into_iter().chain(silent).collect();
    (!all.is_empty()).then(|| all.join(" "))
}

pub fn who_should(agent: &str) -> String {
    format!("{agent} isn't responding. Choose another agent.")
}

pub fn not_known(computer: &str) -> String {
    format!("Nova hasn't connected to {computer} yet, so nothing can start there.")
}

pub const ONLY_READ: &str = "You have read-only access";
pub const TO_THE_ROOM: &str = "Message everyone here";
pub const TO_THE_ROOM_OR_AGENT: &str = "Message everyone, or @agent";

/// "34.5k", "903M", "1.2B": three digits at most. Rounded and never cut. `exact` is the same to the last one.
pub fn tokens(count: u64) -> String {
    let (one, sign) = match count {
        0..1_000 => return count.to_string(),
        1_000..999_500 => (1e3, 'k'),
        999_500..999_500_000 => (1e6, 'M'),
        _ => (1e9, 'B'),
    };
    let many = count as f64 / one;
    let says = if many >= 99.95 { format!("{many:.0}") } else { format!("{many:.1}") };
    format!("{}{sign}", says.strip_suffix(".0").unwrap_or(&says))
}

/// "903,412,345", for whoever points at a short one or hears it.
pub fn exact(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// "1,250", "42.5": of thousandths, no finer than hundredths.
pub fn thousandths(many: u64) -> String {
    match (many.saturating_add(5) / 10, many) {
        (0, 1..) => "under 0.01".into(),
        (n, _) if n.is_multiple_of(100) => exact(n / 100),
        (n, _) => format!("{}.{}", exact(n / 100), format!("{:02}", n % 100).trim_end_matches('0')),
    }
}

/// "$12.50", "12.50 CHF": of thousandths, with the short name of the currency.
pub fn money(many: u64, unit: &str) -> String {
    let n = many.saturating_add(5) / 10;
    let cents = if n.is_multiple_of(100) { String::new() } else { format!(".{:02}", n % 100) };
    let much = format!("{}{cents}", exact(n / 100));
    match unit {
        "usd" => format!("${much}"),
        "eur" => format!("€{much}"),
        "gbp" => format!("£{much}"),
        other => format!("{much} {}", other.to_uppercase()),
    }
}

/// "$13,202" of millionths, and the cents as long as they matter. What has a price is never nothing.
pub fn dollars(millionths: u64) -> String {
    match (millionths + 5_000) / 10_000 {
        0 => "under $0.01".into(),
        cents @ ..10_000 => format!("${}.{:02}", cents / 100, cents % 100),
        cents => format!("${}", exact((cents + 50) / 100)),
    }
}

/// "1.9k tokens written, 12k read": only what was said, and nothing of zero.
pub fn used(wrote: Option<u64>, read: Option<u64>) -> Option<String> {
    let some = |it: Option<u64>| it.filter(|n| *n > 0).map(tokens);
    match (some(wrote), some(read)) {
        (Some(wrote), Some(read)) => Some(format!("{wrote} tokens written, {read} read")),
        (Some(wrote), None) => Some(format!("{wrote} tokens written")),
        (None, read) => read.map(|read| format!("{read} tokens read")),
    }
}

/// "182k to 24k tokens": as much of it as its program says.
pub fn compacted(it: &nova_model::Compacted) -> String {
    match (it.was, it.now) {
        (Some(was), Some(now)) => format!("{} to {} tokens", tokens(was), tokens(now)),
        _ => String::new(),
    }
}

/// How full the context is, for whoever points at its number.
pub fn context(it: &nova_model::Fill) -> String {
    let itself = it.mark().map_or(String::new(), |at| format!(", compacts automatically at {:.0}%", at * 100.0));
    let fills: Vec<_> =
        fills(it).into_iter().rev().map(|(name, n)| format!("{} {}", name.to_lowercase(), tokens(n))).collect();
    let with = if fills.is_empty() { String::new() } else { format!(". {}", capital(&fills.join(", "))) };
    format!("{} of {}{itself}{with}", tokens(it.used), tokens(it.all))
}

/// What fills an agent's memory, as far as its program says it.
pub fn fills(it: &nova_model::Fill) -> Vec<(&'static str, u64)> {
    let all = it.parts.map(|it| {
        let (tools, rules) = match it.rules {
            Some(rules) => (Some(it.tools.saturating_sub(rules)), ("Instructions", Some(rules))),
            None => (None, ("Instructions and tools", Some(it.tools))),
        };
        [("Messages", Some(it.talk)), ("Files", it.files), ("Tools", tools), rules]
    });
    all.into_iter().flatten().filter_map(|(name, count)| Some((name, count.filter(|n| *n > 0)?))).collect()
}

/// What the person says to Nova while this is open, so that "this one" means something.
pub fn with_open(text: &str, name: &str, id: nova_model::ThingId) -> String {
    let name: String = name.chars().filter(|c| !matches!(c, '[' | ']' | '\n')).collect();
    format!("{text}{IN_FRONT}{name}](nova:{})", nova_model::tools::short(id.0))
}

/// The same again: the words, and what was open, by its name and its link.
pub fn said_with(text: &str) -> (&str, Option<(&str, &str)>) {
    let parts = text.rsplit_once(IN_FRONT).and_then(|(words, rest)| {
        let (name, link) = rest.strip_suffix(')')?.split_once("](")?;
        nova_model::tools::end_of(link.strip_prefix("nova:")?)?;
        Some((words, (name, link)))
    });
    parts.map_or((text, None), |(words, open)| (words, Some(open)))
}

/// "To Till", "To Till and Prices", "To Till, Prices" and "and 2 more": the names give way, the number does not.
pub fn to(names: &[&str]) -> (String, Option<String>) {
    match names {
        [one, two] => (format!("To {one} and {two}"), None),
        [one, two, more @ ..] => (format!("To {one}, {two}"), Some(format!("and {} more", more.len()))),
        _ => (format!("To {}", names.concat()), None),
    }
}

/// A message that answers a question goes to the agent with that question in front. The question, and what the person said.
pub fn answers(text: &str) -> Option<(&str, &str)> {
    text.strip_prefix("You asked: ")?.split_once("\nMy answer: ")
}

/// Nobody is asked more at once. What has more of them is a text that somebody put there.
const ANSWERS: usize = 20;

/// After a break the answers to all that was asked go together, each with its own question in front. Nothing for a message that
/// answers one.
pub fn answers_each(text: &str) -> Vec<(&str, &str)> {
    let (mut all, mut rest) = (vec![], text);
    // A question with no answer behind it is a word of the person.
    let last = text.rfind("\nMy answer: ").unwrap_or(0);
    while let Some((asked, says)) = answers(rest).filter(|_| all.len() <= ANSWERS) {
        let from = text.len() - says.len();
        let next = text[from..last.max(from)].find("\n\nYou asked: ");
        all.push((asked, next.map_or(says, |at| &says[..at])));
        let Some(at) = next else { break };
        rest = &says[at + 2..];
    }
    if (2..=ANSWERS).contains(&all.len()) { all } else { vec![] }
}

/// The questions that a message answers.
pub(crate) fn answered(text: &str) -> Vec<&str> {
    let each = answers_each(text);
    if each.is_empty() {
        answers(text).map(|it| it.0).into_iter().collect()
    } else {
        each.into_iter().map(|it| it.0).collect()
    }
}

/// One picture that an answer shows, `shots/before.png | Before`: its file, and what stands under it.
pub fn shot(line: &str) -> Option<(&str, &str)> {
    let (path, says) = line.split_once('|').unwrap_or((line, ""));
    let (path, says) = (path.trim(), says.trim());
    (!path.is_empty() && !says.contains('|') && !path.contains("://")).then_some((path, says))
}

/// An answer on its way: where its last thought begins, and that thought as it will look.
pub fn on_its_way(text: &str) -> (usize, Cow<'_, str>) {
    on_its_way_with(text, true)
}

/// `heads`: a heading is larger than the rest, so it comes as a whole. Else it comes word by word, as all that is bold.
pub fn on_its_way_with(text: &str, heads: bool) -> (usize, Cow<'_, str>) {
    let (mut from, mut at, mut code, mut gap) = (0, 0, false, false);
    // Cards are one thing, whatever stands between them.
    let mut cards = 0_usize;
    // How far in the words of the last thing of a list stand, and whether code is over that stands in none.
    let (mut inside, mut apart, mut over) = (0, false, false);
    // What a heading heads stays with it: how far the two stand apart goes by both.
    let mut headed = false;
    for line in text.split_inclusive('\n') {
        let words = line.trim();
        let far = line.len() - line.trim_start_matches(' ').len();
        if std::mem::take(&mut over) {
            // Whatever follows it is something new, also the next number of a list that this code has ended.
            if words.is_empty() {
                over = true
            } else if cards == 0 {
                (from, inside) = (at, 0)
            }
        }
        if !code && far == 0 {
            let sign = line.trim_start_matches(|c: char| c.is_ascii_digit());
            let digits = line.len() - sign.len();
            if sign.starts_with(if digits > 0 { ['.', ')', ')'] } else { ['-', '*', '+'] })
                && sign[1..].starts_with(' ')
            {
                inside = digits + 2;
            } else if gap && !words.is_empty() {
                inside = 0;
            }
        }
        if words.starts_with("```") {
            if code { over = apart } else { apart = far < inside.max(1) }
        }
        let free = gap && !headed && !code && cards == 0;
        if free && !words.is_empty() && !line.starts_with([' ', '\t']) && !goes_on(words) {
            from = at
        }
        headed = if words.is_empty() { headed } else { !code && heads_on(words) };
        code ^= words.starts_with("```");
        if words.starts_with(":::") && !code {
            cards = if words.ends_with(':') { cards.saturating_sub(1) } else { cards + 1 };
        }
        gap = words.is_empty();
        at += line.len();
    }
    (from, closed(&text[from..], heads))
}

/// How an agent heads what is still to do, in its own words.
const TO_DO: &str = "open|todo|to do|next|missing|offen|open questions|open points|still open|still to do|still missing|left to do|what is left|what's left|\
    remaining work|next steps|not done|not yet|not tested|not checked|not verified|not tried|not run|not finished|noch offen|noch zu tun|nicht getestet|\
    nicht geprüft|nächste schritte";

/// "Still open", "Not tested yet:", but not "Open the door".
pub fn still_open(head: &str) -> bool {
    let head = head.trim().to_lowercase();
    let goes_on = |it: &str| {
        head.strip_prefix(it)
            .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric) && (it.len() > 6 || !rest.starts_with(' ')))
    };
    TO_DO.split('|').any(goes_on)
}

/// What opens a block in a diagram that `end` closes.
const BLOCKS: &str = " subgraph alt loop opt par critical break rect box ";

/// A diagram that is written now: where its fence begins in what is shown, and what of it can be drawn: its whole lines, with
/// an end for each block that has none yet. `waits`: what is here and not shown yet.
pub fn drawing(shown: &str, waits: &str) -> Option<(usize, String)> {
    const FENCE: &str = "```mermaid";
    let (mut at, mut open) = (0, None);
    for line in shown.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            open = if open.is_none() { Some(at) } else { None };
        }
        at += line.len();
    }
    let from = open?;
    let all = shown[from..].to_owned() + waits;
    let (head, code) = all.split_once('\n').map_or((all.trim(), None), |(head, code)| (head.trim(), Some(code)));
    // Its first letters could be those of any code: that is not shown for a moment either.
    if !if code.is_some() { head == FENCE } else { FENCE.starts_with(head) } {
        return None;
    }
    let code = code.unwrap_or_default();
    let code = &code[..code.find("```").or(code.rfind('\n').map(|at| at + 1)).unwrap_or(0)];
    let mut ends = vec![];
    for line in code.lines().map(str::trim) {
        let first = line.split(' ').next().unwrap_or_default();
        if line.ends_with('{') {
            ends.push("}\n");
        } else if !first.is_empty() && BLOCKS.contains(&format!(" {first} ")) {
            ends.push("end\n");
        } else if first == "note" && !line.contains(':') {
            ends.push("end note\n");
        } else if first == "end" || first == "}" {
            ends.pop();
        }
    }
    Some((from, ends.iter().rev().fold(code.to_owned(), |all, end| all + end)))
}

/// As many letters are as wide as the sign of a link.
const SIGN: usize = 3;

/// A fenced line and everything inside it are code. Only the opening character,
/// at least its run length and whitespace afterwards can close a CommonMark fence.
fn in_fence(line: &str, fence: &mut Option<(u8, usize)>) -> bool {
    // A list item's content can begin four or more spaces into the line.
    let row = line.trim_start();
    let Some(sign) = row.bytes().next().filter(|it| b"`~".contains(it)) else { return fence.is_some() };
    let length = row.bytes().take_while(|it| *it == sign).count();
    if let Some((opened, count)) = *fence {
        if sign == opened && length >= count && row[length..].trim().is_empty() {
            *fence = None;
        }
        return true;
    }
    if length >= 3 && (sign != b'`' || !row[length..].contains('`')) {
        *fence = Some((sign, length));
        return true;
    }
    false
}

/// Advice has a separate marker. Without the space a star can belong to a name,
/// glob or pointer. Stars inside code spans do not close that marker.
fn advice(cell: &str) -> Option<&str> {
    let rest = cell.trim().strip_prefix('*')?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let (mut at, mut code) = (0, None);
    let bytes = rest.as_bytes();
    while at < bytes.len() {
        let sign = bytes[at];
        let run = bytes[at..].iter().take_while(|it| **it == sign).count();
        if sign == b'`' {
            code = match code {
                Some(n) if n == run => None,
                None => Some(run),
                had => had,
            };
        } else if code.is_none() {
            if sign == b'\\' {
                at += 2;
                continue;
            }
            if sign == b'*' && run % 2 == 1 {
                return None;
            }
        }
        at += run;
    }
    // An unfinished code span is still literal Markdown. Wait rather than let
    // its star consume a glob when Markdown finds no closing backtick.
    code.is_none().then_some(rest)
}

/// The longest word and the longest cell of each column of each table, in letters, by its rows so far. A cell that needs more
/// gives its column some to spare, so that this is seldom, and none gets narrower again.
pub fn columns(text: &str) -> Vec<Vec<[usize; 2]>> {
    let (mut all, mut inside, mut fence) = (Vec::<Vec<[usize; 2]>>::new(), false, None);
    for line in text.replace("\\|", "/").lines() {
        let code = in_fence(line, &mut fence);
        let line = line.trim();
        let row = line.strip_prefix('|').filter(|_| !code);
        if row.is_some() && !inside {
            all.push(vec![])
        }
        inside = row.is_some();
        let (Some(row), Some(columns)) = (row, all.last_mut()) else { continue };
        if is_rule(line) {
            continue;
        }
        for (i, cell) in row.trim_end_matches('|').split('|').enumerate() {
            // Of a capital, an m and a w two take the room of three.
            let letters = |it: &str| {
                it.chars().count() + it.chars().filter(|c| c.is_uppercase() || "mw".contains(*c)).count().div_ceil(2)
            };
            // The sign of a link, or of advice, stands before its first word and never without it.
            let marked = cell.trim().strip_prefix('*').and_then(|it| it.strip_suffix('*'));
            let advice = advice(cell).is_some() || marked.is_some_and(|it| !it.starts_with('*'));
            let sign = if advice || cell.contains("](") || cell.contains("://") { SIGN } else { 0 };
            let literal = cell.trim().strip_prefix('*').filter(|it| !advice && !it.starts_with('*'));
            let cell = literal.map_or_else(|| nova_model::plain(cell), |it| format!("*{}", nova_model::plain(it)));
            let (word, long) =
                (cell.split_whitespace().map(letters).max().unwrap_or(0) + sign, letters(&cell).max(3) + sign);
            match columns.get_mut(i) {
                Some(it) => *it = [it[0].max(word), if long > it[1] { long + long / 4 } else { it[1] }],
                None => columns.push([word, long + long / 4]),
            }
        }
    }
    all
}

/// A chart, a table or cards, with or without a name: something that is looked at and not only read.
pub fn is_part(text: &str) -> bool {
    let named = text.starts_with("**").then(|| text.split_once("**\n\n")).flatten();
    ["```mermaid", ":::cards", "|"].iter().any(|it| named.map_or(text, |it| it.1).starts_with(it))
}

/// The line under the head of a table.
fn is_rule(line: &str) -> bool {
    line.starts_with('|') && line.trim().bytes().all(|b| b"|:- ".contains(&b))
}

/// Numbers stand at the right, one under the other, also when the agent did not say so: in each column but the first whose
/// first cell is one. What was kept before the engine left out the marks of a maker is without them here.
pub fn numbers(text: &str) -> Cow<'_, str> {
    if let (Cow::Owned(said), _) = nova_model::marks::out(text) {
        return Cow::Owned(numbers(&said).into_owned());
    }
    let is_number = |cell: &str| {
        let (cell, sign) = (cell.trim().trim_matches('*'), |c: char| " -+~<>$€£%.,".contains(c));
        let unit = cell.trim_start_matches(|c: char| c.is_ascii_digit() || sign(c));
        cell.contains(|c: char| c.is_ascii_digit()) && unit.len() < 4 && unit.chars().all(char::is_alphabetic)
    };
    let (mut made, mut kept) = (String::new(), 0);
    for (at, _) in text.match_indices("\n|") {
        let mut lines = text[at + 1..].lines();
        let (Some(rule), Some(first)) =
            (lines.next().filter(|it| is_rule(it)), lines.next().filter(|it| it.starts_with('|')))
        else {
            continue;
        };
        let mut cells = first.split('|');
        let sides = rule.split('|').enumerate().map(|(i, side)| {
            let number = cells.next().is_some_and(is_number);
            if i > 1 && number && !side.contains(':') { "--:" } else { side }
        });
        made += &text[kept..=at];
        made += &sides.collect::<Vec<_>>().join("|");
        kept = at + 1 + rule.len();
    }
    if kept == 0 { Cow::Borrowed(text) } else { Cow::Owned(made + &text[kept..]) }
}

/// A star followed by a space before the words of a cell says that they are advice or a guess, as in a choice. Nobody closes it, so Markdown would
/// show it as a letter: closed, those words are one piece with a look of its own.
pub fn starred(text: &str) -> Cow<'_, str> {
    if !text.contains('*') || !text.contains('|') {
        return text.into();
    }
    let closes = |cell: &str| advice(cell).map(|rest| format!(" *{rest}* "));
    let (mut out, mut fence) = (String::with_capacity(text.len() + 8), None);
    for line in text.split_inclusive('\n') {
        let row = line.trim_start();
        let code = in_fence(line, &mut fence);
        if code || !row.starts_with('|') {
            out += line;
            continue;
        }
        let bare = line.trim_end_matches(['\r', '\n']);
        let mut from = 0;
        for end in bare.match_indices('|').map(|it| it.0).chain([bare.len()]) {
            if end < bare.len() && bare[..end].ends_with('\\') {
                continue;
            }
            let cell = &bare[from..end];
            out += closes(cell).as_deref().unwrap_or(cell);
            out += if end < bare.len() { "|" } else { &line[end..] };
            from = (end + 1).min(bare.len());
        }
    }
    if out == text { text.into() } else { out.into() }
}

fn closed(text: &str, heads: bool) -> Cow<'_, str> {
    let (mut code, mut fence) = (false, 0);
    // Marks do not reach from one line of a list to the next.
    let (mut at, mut from, mut last) = (0, 0, 0);
    // Where the table begins that is written now, and its lines so far.
    let (mut table, mut rows) = (0, 0);
    // In a formula of several lines no line begins a list.
    let mut summed = false;
    for line in text.split_inclusive('\n') {
        let words = line.trim();
        last = at;
        if !words.starts_with('|') {
            rows = 0;
        } else {
            table = if rows == 0 { at } else { table };
            rows += 1;
        }
        if words.starts_with("```") {
            (code, fence) = (!code, at)
        }
        if !summed && (words.is_empty() || goes_on(words) || words.starts_with('#')) {
            from = at
        }
        summed = words == "\\[" || (words == "$$") != summed && words != "\\]";
        at += line.len();
    }
    let line = text[last..].trim();
    if code {
        // What it is written in, and what kind of drawing it is, one knows once that word is whole.
        let known = text[fence..].split_once('\n').is_some_and(|(head, inside)| {
            head.trim() != "```mermaid" || inside.trim_start().contains(char::is_whitespace)
        });
        if !known {
            return Cow::Borrowed(text[..fence].trim_end());
        }
        let ends = !line.is_empty() && line.bytes().all(|b| b == b'`');
        return Cow::Borrowed(if ends { &text[..last] } else { text });
    }
    // The line that ends a piece of code is all there.
    if text.trim_end().lines().next_back().is_some_and(|it| it.trim_start().starts_with("```")) {
        return Cow::Borrowed(text);
    }
    // Rows are a table only once the first one under their head is whole: it says on which side each column stands.
    if rows == 1 || rows == 2 || rows == 3 && !text.ends_with('\n') {
        return Cow::Borrowed(text[..table].trim_end());
    }
    // What opens or closes a card is a whole line.
    if !text.ends_with('\n') && (line.starts_with(":::") || line == "::" || line == ":") {
        return Cow::Borrowed(text[..last].trim_end());
    }
    // The beginning of a list, a heading, a line across or code, of which nothing is there yet.
    let shown = marks(text, from);
    // A line that is bold from end to end is a heading, which one knows by what comes behind it.
    let bold = shown.get(from..).and_then(|it| it.trim_start().strip_prefix("**")?.strip_suffix("**"));
    if heads && bold.is_some_and(|it| it.len() < 80 && !it.contains("**")) {
        return Cow::Borrowed(text[..from].trim_end());
    }
    let (before, line) = shown.trim_end().rsplit_once('\n').unwrap_or(("", shown.trim()));
    let number = line.trim().strip_suffix(['.', ')']).unwrap_or(line.trim());
    let number = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    if number || line.trim().bytes().all(|b| b"-*+=#>`_~|".contains(&b)) {
        return Cow::Owned(before.trim_end().into());
    }
    shown
}

/// The marks within one block, the last of `text`.
fn marks(text: &str, from: usize) -> Cow<'_, str> {
    let signs = text.as_bytes();
    let letter = |at: usize| text[at..].chars().next().is_some_and(char::is_alphanumeric);
    let after_letter = |at: usize| text[..at].chars().next_back().is_some_and(char::is_alphanumeric);
    // What is open, the sign, how often it stands and where.
    let mut open: Vec<(u8, usize, usize)> = vec![];
    let mut end = text.trim_end().len();
    let mut at = from;
    // The point of a list is no mark. A star is one only before a space.
    let begins = |at: usize| signs[at] == b'*' && signs.get(at + 1).is_none_or(|b| !b.is_ascii_whitespace());
    while signs.get(at).is_some_and(|b| b" \t*+->#".contains(b)) && !begins(at) {
        at += 1;
    }
    while at < end {
        let sign = signs[at];
        let long = signs[at..end].iter().take_while(|b| **b == sign).count();
        let next = at + long;
        match sign {
            b'$' | b'\\' if let Some((long, ends)) = sum(&text[from..end], at - from) => {
                // Half a formula is only signs that nobody reads.
                let Some(to) = ends else {
                    end = at;
                    break;
                };
                at += long + to;
                continue;
            }
            b'\\' => {
                at += 2;
                continue;
            }
            b'`' => {
                // As many of them again, and no more.
                let ticks = |at: usize| signs[at..end].iter().take_while(|b| **b == b'`').count();
                let closes = |at: &usize| signs[*at] == b'`' && signs[at - 1] != b'`' && ticks(*at) == long;
                let Some(found) = (next..end).find(closes) else {
                    // Half a name can look like another thing, and one that grows jumps to the next line.
                    if end - next < 60 {
                        end = at;
                    } else {
                        open.push((sign, long, at));
                    }
                    break;
                };
                at = found + long;
                continue;
            }
            b'*' | b'_' | b'~' => {
                let closes = open.iter().rposition(|it| it.0 == sign);
                let spaced = signs[at - usize::from(at > 0)].is_ascii_whitespace() || at == 0;
                if let Some(i) = closes.filter(|_| !spaced) {
                    let left = open[i].1.saturating_sub(long);
                    open.truncate(i + usize::from(left > 0));
                    if left > 0 {
                        if next == end {
                            // Half of its end is there.
                            end = at;
                            break;
                        }
                        open[i].1 = left;
                    }
                } else if next == end {
                    if spaced || !after_letter(at) {
                        end = at;
                    }
                } else if !signs[next].is_ascii_whitespace() && !after_letter(at) && (sign != b'~' || long == 2) {
                    open.push((sign, long, at));
                }
            }
            // No mark reaches from one cell of a table to the next.
            b'|' if text[from..].trim_start().starts_with('|') => open.clear(),
            b'[' if next == end => end = at,
            b'[' if letter(next) || signs[next] == b'`' => open.push((sign, 1, at)),
            b']' => {
                if let Some(i) = open.iter().rposition(|it| it.0 == b'[') {
                    let leads = text[next..end].starts_with('(').then(|| link_end(&text[next..end]));
                    if next == end || leads == Some(None) {
                        open.truncate(i);
                        return Cow::Owned(finish(format!("{}](#)", &text[..at]), &open));
                    }
                    if let Some(to) = leads.flatten() {
                        open.truncate(i);
                        at = next + to;
                        continue;
                    }
                    // It is no link: only brackets.
                    open.remove(i);
                }
            }
            _ => {}
        }
        at = text.ceil_char_boundary(next);
    }
    let mut out = text[..end].trim_end();
    // One that nothing follows is not there yet.
    while let Some((_, long, begin)) = open.last().copied()
        && out.len() <= begin + long
    {
        out = text[..begin].trim_end();
        open.pop();
    }
    if open.is_empty() { Cow::Borrowed(out) } else { Cow::Owned(finish(out.to_owned(), &open)) }
}

/// A formula that begins here: how long the sign is that opens it, and behind it where it is over. That is nothing while it
/// comes. None: it is none, as in `$5` and `$HOME is`, or it takes longer than one looks at an empty place.
fn sum(text: &str, at: usize) -> Option<(usize, Option<usize>)> {
    let here = &text[at..];
    let (opens, ends, most) = [("$$", "$$", 400), ("\\[", "\\]", 400), ("\\(", "\\)", 100), ("$", "$", 100)]
        .into_iter()
        .find(|it| here.starts_with(it.0))
        .or((here == "\\").then_some(("\\", "", 1)))?;
    let inside = &here[opens.len()..];
    if opens == "$" && inside.starts_with(|c: char| c.is_whitespace() || c.is_ascii_digit()) {
        return None;
    }
    if let Some(to) = inside.find(ends).filter(|_| !ends.is_empty()) {
        return Some((opens.len(), Some(to + ends.len())));
    }
    let word = |it: &str| it.len() > 1 && it.chars().all(char::is_alphabetic);
    let words: Vec<_> = inside.split_whitespace().map(word).collect();
    let reads = opens.starts_with('$') && !inside.contains('\\') && words.windows(2).any(|it| it == [true, true]);
    (!reads && inside.len() < most && (opens.len() == 2 || !inside.contains('\n'))).then_some((opens.len(), None))
}

/// Behind the bracket that ends where a link leads.
fn link_end(text: &str) -> Option<usize> {
    let mut deep = 0;
    text.char_indices().find_map(|(i, sign)| {
        deep += i32::from(sign == '(') - i32::from(sign == ')');
        (deep == 0).then_some(i + 1)
    })
}

fn finish(mut text: String, open: &[(u8, usize, usize)]) -> String {
    for (sign, long, _) in open.iter().rev() {
        match sign {
            b'[' => text.push_str("](#)"),
            _ => text.extend(std::iter::repeat_n(char::from(*sign), *long)),
        }
    }
    text
}

/// A line that heads what follows: "# Tea", "**Tea**", or the one under a title.
fn heads_on(line: &str) -> bool {
    let bold = line.strip_prefix("**").and_then(|it| it.strip_suffix("**"));
    line.starts_with('#') || bold.is_some_and(|it| !it.contains("**")) || line.bytes().all(|b| b"=-".contains(&b))
}

/// A line that belongs to the words before it.
fn goes_on(line: &str) -> bool {
    // Also "1" alone: the point after it may be on its way.
    let number = line.split(['.', ')']).next().is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let begins = line.bytes().all(|b| b"-*+`".contains(&b));
    number || begins || ["- ", "* ", "+ ", "|", ">", "```", "---"].iter().any(|it| line.starts_with(it))
}

/// Where the pictures lie that an answer shows: `![The till](shots/till.png)`.
pub(crate) fn pictures_in(text: &str) -> Vec<String> {
    let to = |it: &str| {
        let to = it.split_once("](")?.1;
        let to = match to.strip_prefix('<') {
            Some(to) => to.split_once('>')?.0,
            // A title can stand behind it.
            None => to.split([')', ' ', '\n']).next()?,
        };
        Some(nova_model::files::plain(to))
    };
    text.split("![").skip(1).filter_map(to).collect()
}

/// What an agent wrote for the app of its maker, as our own shapes: a file it names, what it did, and what one could say
/// next. Leave the stored words intact.
pub fn citations(text: &str, live: bool) -> Cow<'_, str> {
    match signals::out(text, live, signal) {
        Cow::Borrowed(text) => file_citations(text, live, false),
        Cow::Owned(text) => Cow::Owned(file_citations(&text, live, false).into_owned()),
    }
}

/// A quiet line says what the agent says that it did or saw, and leads nowhere.
pub const DID: &str = "nova:did/";
const SAY: &str = "nova:say/";

fn signal(it: &signals::Signal) -> Option<String> {
    if it.name == signals::FILE {
        return None;
    }
    let link = |says: &str, to: &str| format!("[{}]({to})", link_name(says));
    Some(match it.means() {
        Means::Did { says, to: Some(to) } => link(&signals::its_word(&says), &encode(to, "()<> \"")),
        Means::Did { says, to: None } => link(&signals::its_word(&says), &format!("{DID}change")),
        Means::Saw(title) => link(&signals::its_word(title), &format!("{DID}page")),
        Means::Lacks(says) => link(says, &format!("{DID}lacks")),
        Means::Next { says, whole } => link(says, &format!("{SAY}{}", encode(whole, "%()<>[] \"\\`*_&#?\n"))),
        Means::Comment { title, says, file, line } => {
            let name = &file[name_in(file)..];
            let place = line.map_or(String::new(), |it| format!(":{it}"));
            let file = file.replace('\\', "/");
            let safe =
                !name.is_empty() && !scheme(&file) && !file.starts_with("//") && !file.contains(char::is_control);
            let file = match safe {
                true if drive(&file) => {
                    link(&format!("{name}{place}"), &format!("file:///{}{place}", encode(&file, "()<> \"")))
                }
                true => link(&format!("{name}{place}"), &format!("{}{place}", encode(&file, "()<> \""))),
                false => String::new(),
            };
            let title = if title.is_empty() { String::new() } else { format!("**{}**", link_name(title)) };
            [&*file, &title, says].into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(" ")
        }
        Means::Nothing => String::new(),
    })
}

/// What a press on such a link writes in the box.
pub fn offered(link: &str) -> Option<String> {
    let mut rest = link.strip_prefix(SAY)?.bytes();
    let mut all = vec![];
    while let Some(b) = rest.next() {
        let hex = |b: Option<u8>| (b? as char).to_digit(16);
        all.push(if b == b'%' { (hex(rest.next())? * 16 + hex(rest.next())?) as u8 } else { b });
    }
    String::from_utf8(all).ok()
}

fn file_citations(text: &str, live: bool, copy: bool) -> Cow<'_, str> {
    const START: &str = ":codex-file-citation{";
    let mut end = text.len();
    if live
        && let Some(at) = text.rfind(':')
        && START.starts_with(&text[at..])
        && !in_code(&text[..at])
    {
        end = at - usize::from(text[..at].ends_with(':'));
    }
    let (mut out, mut done) = (String::new(), 0);
    for (at, _) in text[..end].match_indices(START) {
        let begin = at - usize::from(text[..at].ends_with(':'));
        if begin < done || text[..begin].ends_with('\\') || in_code(&text[..at]) {
            continue;
        }
        let body = &text[at + START.len()..end];
        let line = body.split_once('\n').map_or(body, |(line, _)| line);
        let Some((path, rest)) = cited(line) else {
            if live && line.len() == body.len() {
                end = begin;
                break;
            }
            continue;
        };
        if path.is_empty()
            || path.ends_with('/')
            || path.starts_with("//")
            || scheme(&path)
            || path.contains(char::is_control)
        {
            continue;
        }
        out += &text[done..begin];
        if copy {
            out += &path;
        } else {
            let start = if drive(&path) || path.starts_with('/') { "file://" } else { "file:///" };
            let to = files::file_url(&path);
            out += &format!("[{}]({})", link_name(&path[name_in(&path)..]), encode(&to[start.len()..], "()<> &[]\""));
        }
        done = at + START.len() + line.len() - rest.len();
    }
    if done == 0 { Cow::Borrowed(&text[..end]) } else { Cow::Owned(out + &text[done..end]) }
}

/// A quoted value may contain spaces and braces. Never take a path out of another field.
fn cited(mut fields: &str) -> Option<(String, &str)> {
    let mut path = None;
    loop {
        fields = fields.trim_start();
        if let Some(rest) = fields.strip_prefix('}') {
            return Some((path?, rest));
        }
        let (key, value) = fields.split_once('=')?;
        if key.trim_end().is_empty() || !key.trim_end().bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return None;
        }
        let value = value.trim_start();
        let quote @ ('"' | '\'') = value.chars().next()? else { return None };
        let value = &value[1..];
        let (end, _) = value
            .match_indices(quote)
            .find(|(at, _)| value[..*at].bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 0)?;
        if key.trim_end() == "path" {
            if path.is_some() {
                return None;
            }
            let value = value[..end].replace(&format!("\\{quote}"), &quote.to_string());
            path = Some(value.replace(r"\\", "/").replace('\\', "/"));
        }
        fields = &value[end + 1..];
    }
}

fn link_name(name: &str) -> String {
    // A backslash before a bracket starts a formula in the window.
    name.chars().map(|c| if "\\[]*_`<&$|~".contains(c) { format!("&#{};", c as u32) } else { c.into() }).collect()
}

fn encode(text: &str, reserved: &str) -> String {
    text.chars().map(|c| if reserved.contains(c) { format!("%{:02X}", c as u32) } else { c.into() }).collect()
}

fn drive(path: &str) -> bool {
    matches!(path.as_bytes(), [d, b':', b'/' | b'\\', ..] if d.is_ascii_alphabetic())
}

fn scheme(path: &str) -> bool {
    !drive(path)
        && path.split_once(':').is_some_and(|(s, _)| {
            s.starts_with(|c: char| c.is_ascii_alphabetic())
                && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        })
}

/// Whether what comes next stands in an example of code, where nothing is a link.
fn in_code(before: &str) -> bool {
    Examples::new(before).has(before.len())
}

/// The same for places of a text that come one after the other, so that no letter is read twice.
struct Examples<'a> {
    text: &'a str,
    /// Read up to here, and where the line of that begins.
    read: usize,
    line: usize,
    /// The lines before are within a fence.
    fenced: bool,
    /// So many ticks opened an example in this line.
    open: usize,
}

impl<'a> Examples<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, read: 0, line: 0, fenced: false, open: 0 }
    }

    /// Never for a place before the last one, or between two ticks.
    fn has(&mut self, at: usize) -> bool {
        #[cfg(test)]
        tests::READ.set(tests::READ.get() + at - self.read);
        for (end, _) in self.text[self.read..at].match_indices('\n') {
            self.fenced ^= fence(&self.text[self.line..self.read + end]);
            (self.line, self.open) = (self.read + end + 1, 0);
        }
        for ticks in self.text[self.read.max(self.line)..at].split(|c| c != '`').filter(|s| !s.is_empty()) {
            if self.open == 0 {
                self.open = ticks.len()
            } else if self.open == ticks.len() {
                self.open = 0
            }
        }
        self.read = at;
        self.fenced ^ fence(&self.text[self.line..at]) || self.open != 0
    }
}

fn fence(line: &str) -> bool {
    line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~")
}

/// An agent names a helper by six letters, `d26ac5`, which say nothing to a person. `who` says how that one is called and which
/// sign it has: its name is a link to it then, with that behind the address. A piece of a longer word, of an
/// address or of an example stays what it is.
pub fn helpers_by_name<S: Display>(text: &str, who: impl Fn(&str) -> Option<(String, S)>) -> Cow<'_, str> {
    helpers(text, who, false)
}

pub(crate) fn answer_copy<S: Display>(text: &str, live: bool, who: impl Fn(&str) -> Option<(String, S)>) -> String {
    let text = nova_model::marks::out(text).0;
    let text = file_citations(&text, live, true);
    let mut out = helpers(&text, who, true).into_owned();
    out.retain(|c| !matches!(c, '\u{e200}'..='\u{e202}'));
    out
}

fn helpers<S: Display>(text: &str, who: impl Fn(&str) -> Option<(String, S)>, copy: bool) -> Cow<'_, str> {
    let hex = |c: &char| c.is_ascii_digit() || ('a'..='f').contains(c);
    let (mut out, mut done, mut at) = (String::new(), 0, 0);
    while let Some(begin) = text[at..].find(|c: char| hex(&c)).map(|it| at + it) {
        let id = text[begin..].split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default();
        at = begin + id.len();
        let (before, after) = (&text[done..begin], &text[at..]);
        let alone = !before.ends_with(|c: char| c.is_alphanumeric() || "/#-_.=@".contains(c))
            && !after.starts_with(['/', '-', '_', '=', '@']);
        let Some((name, sign)) =
            Some(id).filter(|id| id.len() == 6 && alone && id.chars().all(|c| hex(&c))).and_then(&who)
        else {
            continue;
        };
        // One that the agent made a link itself only gets its sign.
        if let Some(link) = before.strip_suffix("](nova:") {
            if in_code(&text[..begin]) {
                continue;
            }
            if copy {
                let Some((prefix, label)) = link.rsplit_once('[').filter(|_| after.starts_with(')')) else { continue };
                out += &format!("{prefix}{label}");
                at += 1;
            } else {
                out += &format!("{before}{id}?{sign}")
            }
            done = at;
            continue;
        }
        let quoted = before.ends_with('`') && after.starts_with('`');
        let (before, end) = if quoted { (&before[..before.len() - 1], at + 1) } else { (before, at) };
        if in_code(&text[..done + before.len()]) || before.ends_with("nova:") {
            continue;
        }
        let itself = before.strip_suffix('[').filter(|_| text[end..].starts_with(&format!("](nova:{id})")));
        if itself.is_none() && before.ends_with('[') && text[end..].starts_with("](") {
            continue;
        }
        let (before, end) = itself.map_or((before, end), |it| (it, end + "](nova:)".len() + id.len()));
        // "Schema (d26ac5)" says it twice.
        let twice = before
            .strip_suffix('(')
            .map(str::trim_end)
            .and_then(|it| it.strip_suffix(&*name))
            .filter(|_| text[end..].starts_with(')'));
        let (before, end) = twice.map_or((before, end), |it| (it, end + 1));
        out += before;
        if copy {
            out += &name
        } else {
            let name: String =
                name.chars().flat_map(|c| "\\[]*_`<".contains(c).then_some('\\').into_iter().chain([c])).collect();
            out += &format!("[{name}](nova:{id}?{sign})");
        }
        (done, at) = (end, end);
    }
    if done == 0 { Cow::Borrowed(text) } else { Cow::Owned(out + &text[done..]) }
}

/// A bare address in a table reads as its site and the first part behind it, or it takes the room of all other columns.
pub fn short_links(text: &str) -> Cow<'_, str> {
    if !text.contains("://") || !text.contains('|') {
        return text.into();
    }
    let (mut out, mut code) = (String::with_capacity(text.len()), false);
    for line in text.split_inclusive('\n') {
        let row = line.trim_start();
        code ^= row.starts_with("```") || row.starts_with("~~~");
        if code || !row.starts_with('|') { out += line } else { short_in(line, &mut out) }
    }
    if out == text { text.into() } else { out.into() }
}

fn short_in(line: &str, out: &mut String) {
    let mut done = 0;
    for (at, _) in line.match_indices("http") {
        let ends = |c: char| c.is_whitespace() || "|()[]<>\"`".contains(c);
        let whole = line[at..].split(ends).next().unwrap_or_default();
        let url = whole.trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '_']);
        let Some(short) = short_address(url).filter(|_| at >= done && !in_code(&line[..at])) else { continue };
        let (before, after) = (&line[done..at], &line[at + url.len()..]);
        if line[at + whole.len()..].starts_with('(') {
            continue;
        }
        // The agent wrote it as its own name.
        let named = before.ends_with('[') && after.starts_with(&format!("]({url})"));
        let pointed = before.ends_with('<') && after.starts_with('>');
        let opens = before.rfind('[') > before.rfind(']');
        if !named
            && (opens
                || before.ends_with("](")
                || before.ends_with(|c: char| c.is_alphanumeric() || "/=\"".contains(c)))
        {
            continue;
        }
        let begins = before.len() - usize::from(named || pointed);
        let name: String =
            short.chars().flat_map(|c| "\\[]*_`<~".contains(c).then_some('\\').into_iter().chain([c])).collect();
        *out += &format!("{}[{name}]({url})", &before[..begins]);
        done = at + url.len() + if named { url.len() + 3 } else { usize::from(pointed) };
    }
    out.push_str(&line[done..]);
}

/// "x.com/someone" of a whole address.
pub fn short_address(url: &str) -> Option<String> {
    let (_, name) = address(url).filter(|_| url.starts_with("http://") || url.starts_with("https://"))?;
    let path = url.split_once("://")?.1.split(['?', '#']).next()?.split('/').nth(1).filter(|it| !it.is_empty());
    Some(path.map_or(name.clone(), |path| format!("{name}/{}", nova_model::clip(path, 24))))
}

/// What Markdown reads as a link when it is written as one can: a file with spaces or on a drive, and what the menu of a
/// session copies.
pub fn drives(text: &str) -> Cow<'_, str> {
    match copied_links(text) {
        Cow::Borrowed(text) => file_links(text),
        Cow::Owned(text) => Cow::Owned(file_links(&text).into_owned()),
    }
}

/// `nova://9f3ab2` that stands there by itself leads to what it names.
fn copied_links(text: &str) -> Cow<'_, str> {
    let (mut out, mut done, mut examples) = (String::new(), 0, Examples::new(text));
    for at in nova_model::tools::links_at(text) {
        if text[..at.start].ends_with(['(', '[', '<', '`']) && !text[..at.start].ends_with(" (")
            || examples.has(at.start)
        {
            continue;
        }
        let Some(end) = nova_model::tools::end_of(&text[at.clone()]) else { continue };
        out += &format!("{}[{}](nova:{end})", &text[done..at.start], &text[at.clone()]);
        done = at.end;
    }
    if done == 0 { Cow::Borrowed(text) } else { Cow::Owned(out + &text[done..]) }
}

/// Protect spaces and quotes in file destinations before Markdown reads them. A drive needs a file URL.
fn file_links(text: &str) -> Cow<'_, str> {
    let (mut out, mut done, mut examples) = (String::new(), 0, Examples::new(text));
    for (at, _) in text.match_indices("](") {
        let pointed = text[at + 2..].starts_with('<');
        let begin = at + 2 + usize::from(pointed);
        if begin < done {
            continue;
        }
        let (rest, windows) = (&text[begin..], drive(&text[begin..]));
        let end = if pointed { rest.find('>') } else { link_end(&text[at + 1..]).map(|n| n - 2) };
        let Some(end) = end else { continue };
        let path = &rest[..end];
        if path.contains('\n') || !windows && (!path.contains([' ', '"']) || scheme(path)) {
            continue;
        }
        let path = encode(path, " \"");
        if !windows && !is_file(&path) || examples.has(at) {
            continue;
        }
        out += &text[done..begin];
        if windows {
            out += "file:///"
        }
        out += &path.replace("\\\\", "/").replace('\\', "/");
        done = begin + end;
    }
    if done == 0 { Cow::Borrowed(text) } else { Cow::Owned(out + &text[done..]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    // How many letters were read to know whether a link stands in an example.
    thread_local! { pub(super) static READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

    #[test]
    fn a_link_as_it_is_copied_leads_there_and_one_in_an_example_does_not() {
        let is = "[nova://9f3ab2](nova:9f3ab2)";
        for (written, leads) in [
            ("nova://9f3ab2", is.to_owned()),
            ("See nova://9f3ab2, or (nova://9f3ab2).", format!("See {is}, or ({is}).")),
        ] {
            assert_eq!(drives(written), leads);
        }
        for same in [
            "[it](nova:9f3ab2)",
            "[nova://9f3ab2](nova:9f3ab2)",
            "<nova://9f3ab2>",
            "`nova://9f3ab2`",
            "nova://join/#5d",
        ] {
            assert_eq!(drives(same), same);
        }
        let example = "```\nnova://9f3ab2\n```";
        assert_eq!(drives(example), example);
    }

    /// What asks for leave, what runs on and a helper's line name a command in this way (#730).
    #[test]
    fn a_command_has_no_key_where_it_is_named_in_short() {
        assert_eq!(short(&Tool::Run, "cd shop && ./run --token abc"), "./run --token ***");
        assert_eq!(short(&Tool::Run, "echo abc | docker login --password-stdin"), "echo | docker login");
        assert_eq!(short(&Tool::Run, "npm run build:tokens"), "npm run build:tokens");
    }

    /// An answer that is written is read again with each piece, so its links to files must not each read all before them.
    #[test]
    fn many_links_to_files_read_an_answer_once() {
        for folder in [r"C:\work\nova", "/Users/me/my nova"] {
            // Also all of them in one line.
            for ends in ["\n\n", " "] {
                let text = format!("It is in [upload.rs]({folder}/src/upload.rs) `now`.{ends}").repeat(1_000);
                READ.set(0);
                let out = drives(&text);
                assert_eq!(out.matches("%20").count() + out.matches("file:///").count(), 1_000);
                assert!(READ.get() <= text.len(), "{} letters read of {}", READ.get(), text.len());
            }
        }
    }

    /// `<` is a link that leads there, `#` the same in an example.
    #[test]
    fn a_link_to_a_file_in_an_example_stays_as_it_is() {
        for says in [
            "< `#` < ``a ` #`` <",
            "`#\n< `#",
            "<\n```\n#\n#\n```\n< `#` <",
            "~~~rs\n# `#`\n~~~\n<",
            "- <\n  ```\n  #\n  ```\n- < `#`\n<",
            "```\r\n#\r\n```\r\n<",
            "<\n```\n#\n#",
            r"\`# ` <",
            "< [it](C:/a",
        ] {
            let as_it_is = says.replace(['<', '#'], r"[it](C:\a b.rs)");
            let leads = says.replace('<', "[it](file:///C:/a%20b.rs)").replace('#', r"[it](C:\a b.rs)");
            assert_eq!(drives(&as_it_is), leads);
        }
    }

    /// Who waits for a place is at work in none of the words over a talk.
    #[test]
    fn who_waits_for_a_place_is_not_at_work() {
        let is = |fares| Helper { stands: Some((fares, None)), ..Helper::default() };
        let (works, waits) = (is(Fares::Works), is(Fares::Waits));
        let says = |all: &[&Helper]| {
            let all: Vec<_> = all.iter().map(|it| (*it).clone()).collect();
            (in_short(&all), Stand::helpers(&all, 0).rest(0))
        };
        let same = |it: &str| (it.to_owned(), it.to_owned());
        assert_eq!(says(&[&works, &works]), same("2 working"));
        assert_eq!(says(&[&works, &waits, &waits]), ("1 working".into(), "1 working, 2 waiting".into()));
        assert_eq!(says(&[&waits]), same("1 waiting"));
        assert_eq!(says(&[&waits, &waits]), same("2 waiting"));
    }

    #[test]
    fn an_hour_is_written_as_the_system_of_the_person_writes_it() {
        let at = |h: Ms, m: Ms| h * HOUR + m * 60_000;
        for (wall, whole, halves) in [
            (at(9, 0), "9:00", "9 AM"),
            (at(17, 30), "17:30", "5:30 PM"),
            (at(0, 5), "0:05", "12:05 AM"),
            (at(12, 0), "12:00", "12 PM"),
        ] {
            assert_eq!([hour_as(wall, false), hour_as(wall, true)], [whole, halves]);
            // What stands in a field is read again.
            let when = |it: &str| nova_model::routines::When::read(&format!("every day at {it}"));
            assert_eq!(when(whole), when(halves), "{halves}");
        }
    }

    #[test]
    fn when_it_comes_next_is_a_day_and_an_hour() {
        // Friday, 15 January 2027, eight o'clock, an hour ahead of the world.
        let now = 1_800_000_000_000 - HOUR;
        let says = |hours: Ms| comes(now + hours * HOUR, now, HOUR);
        assert_eq!(
            [1, 16, 48, 24 * 9].map(says),
            ["Today at 9:00", "Tomorrow at 0:00", "Sunday at 8:00", "24 January at 8:00"]
        );
    }
    #[test]
    fn words_table_stars_leave_names_globs_and_code_alone() {
        for cell in ["*.rs", "*args", "*foo", "*Check `*.rs`", "**bold**", "*italic*"] {
            let text = format!("| Name | Value |\n|---|---|\n| item | {cell} |\n");
            assert_eq!(starred(&text), text, "{cell}");
        }
        for cell in ["* Advice", "* Check `*.rs`", "* **Best** choice"] {
            let text = format!("| {cell} |\n");
            let rest = cell.strip_prefix("* ").unwrap();
            assert_eq!(starred(&text), format!("| *{rest}* |\n"));
        }
    }

    #[test]
    fn words_table_fences_keep_their_character_and_opening_length() {
        for (open, inner, close) in [
            ("````markdown", "```", "````"),
            ("~~~~~", "~~~~", "~~~~~"),
            ("```", "~~~", "```"),
            ("~~~~", "````", "~~~~"),
            ("````", "```` trailing", "````"),
        ] {
            let code = format!("{open}\n{inner}\n| * Advice | hidden |\n{close}\n");
            assert_eq!(starred(&code), code);
            assert!(columns(&code).is_empty(), "{code}");
            let text = format!("{code}| * Advice | visible |\n");
            assert_eq!(starred(&text), format!("{code}| *Advice* | visible |\n"));
            assert_eq!(columns(&text).len(), 1);
        }
    }

    #[test]
    fn words_table_names_do_not_reserve_an_advice_dot() {
        assert_eq!(columns("| *args |"), columns("| xargs |"));
        assert_eq!(columns("| *.rs |"), columns("| x.rs |"));
        assert!(columns("| * Advice |")[0][0][0] > columns("| Advice |")[0][0][0]);
    }
    #[test]
    fn words_table_unmatched_code_does_not_hide_a_literal_star() {
        for cell in ["* Check `*.rs", "* Check ``*.rs`", "* Check `*args"] {
            let text = format!("| {cell} |\n");
            assert_eq!(starred(&text), text);
        }
    }

    #[test]
    fn words_table_fenced_examples_in_lists_stay_literal() {
        for prefix in ["10. Example:\n\n", "- a\n  - b\n"] {
            let code = format!("{prefix}    ````markdown\n    ```\n    | * Advice | b |\n    ````\n");
            assert_eq!(starred(&code), code);
            assert!(columns(&code).is_empty());
            assert_eq!(columns(&format!("{code}| real | table |\n")).len(), 1);
        }
    }

    #[test]
    fn the_number_of_the_context_says_what_fills_it_as_far_as_its_program_does() {
        use nova_model::{Fill, Parts};
        let parts = Parts { talk: 45_000, files: Some(20_000), tools: 15_000, rules: Some(5_000) };
        let mut it = Fill { used: 80_000, all: 200_000, parts: Some(parts), shortens_at: Some(160_000), shortened: 0 };
        let first = "80k of 200k, compacts automatically at 80%";
        assert_eq!(context(&it), format!("{first}. Instructions 5k, tools 10k, files 20k, messages 45k"));
        // What an older Nova wrote, and one that does not say what is files.
        it.parts = Some(Parts { files: None, rules: None, ..parts });
        assert_eq!(context(&it), format!("{first}. Instructions and tools 15k, messages 45k"));
        it.parts = None;
        assert_eq!(context(&it), first);
    }
}
