//! Why a request to a model failed, as a value: one table for what all programs and their providers say of it. What a person
//! reads follows from it, and so does what Nova does by itself.

use crate::{decisions, name::by_name};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// More than the model can hold, or than its provider takes at once.
    TooLong,
    /// Nobody is signed in, or it is over.
    SignedOut,
    /// The account pays for nothing that goes with it.
    NoPlan,
    /// This model is gone, or not for this account.
    NoModel,
    /// The model wants a newer program.
    Newer,
    /// Another account is signed in than the one that this session was with.
    OtherAccount,
    /// Something in what was said before is not taken: thinking of another one, a result without its call.
    History,
    /// A picture or a PDF is not taken. Whether it came with the message or lies in what was said before, the engine knows.
    File,
    /// The answer stood still or broke off.
    Silent,
    /// The limit of a plan. Whether it is one of money the driver says.
    Limit,
    Overloaded,
    TooMany,
    Server,
    Offline,
    /// Whatever else, also what a later version knows.
    #[serde(other)]
    Other,
}

/// Each with the words of whoever says it. Claude Code: https://code.claude.com/docs/en/errors. Codex:
/// https://developers.openai.com/codex/app-server. OpenCode: the types of its SDK. The others say what their provider says,
/// and for those the source of OMP has a list (`error/flags.ts` of its package pi-ai).
const TOO_LONG: [&str; 27] = [
    "prompt is too long",
    "prompt_too_long",
    "input is too long",
    "request too large",
    "request_too_large",
    "contextwindowexceeded",
    "contextoverflow",
    "context_length_exceeded",
    "context length exceeded",
    "context_window_exceeded",
    "context window exceeded",
    "context limit reached",
    "exceeds the context",
    "exceeds the available context",
    "exceeded model token limit",
    "exceeds the maximum number of tokens",
    "greater than the context length",
    "maximum context length",
    "maximum prompt length",
    "model's context window",
    "reduce the length of the messages",
    "prompt filled the context window",
    "token limit exceeded",
    "context size has been exceeded",
    "conversation is too long",
    "conversation too long",
    "reduced below the context limit",
];

const SIGNED_OUT: [&str; 19] = [
    "grok login",
    "agy login",
    "devin auth login",
    "login expired",
    "not logged in",
    "not signed in",
    "isn't signed in",
    "sign in again",
    "authentication required",
    "authentication_error",
    "authentication_failed",
    "invalid authentication credentials",
    "unauthorized",
    "unauthenticated",
    "providerautherror",
    "oauth token",
    "token has expired",
    "token expired",
    "token revoked",
];

const HISTORY: [&str; 17] = [
    "tool use concurrency",
    "tool_result",
    "tool_use",
    "tool_call_id",
    "tool output found for function call",
    "tool call found for function call",
    "function_call_output",
    "function response parts",
    "thinking block",
    "`thinking`",
    "redacted_thinking",
    "thinking from another organization",
    "thought_signature",
    "thought signature",
    "encrypted content",
    "encrypted_content",
    "unprocessable by the model",
];

const FILE: [&str; 8] = [
    "could not process image",
    "image in the conversation",
    "image was too large",
    "unsupported image",
    "not support image",
    "pdf too large",
    "pdf is password protected",
    "pdf file was not valid",
];

/// How a connected tool is described. It is the same after a fresh start, and the person has to know which one.
const TOOL: [&str; 2] = ["input_schema", "invalid schema for function"];

const SILENT: [&str; 13] = [
    "mid-response",
    "mid-stream",
    "stopped arriving",
    "before a response was produced",
    "no response was produced",
    "no response from api",
    "never arrived",
    "stream was malformed",
    "idle timeout",
    "idle_timeout",
    " stalled",
    "stream disconnected",
    "responsestreamdisconnected",
];

// What Nova itself says of these. Before 0.0.15 three of them were other words, and those still stand in stores and come from
// older computers.
const NO_MODEL: &str = "Your plan doesn't include this model, or it's no longer available.";
const NO_MODEL_OLD: &str = "Your plan does not open this model, or it is gone.";
const OFFLINE: &str = "No connection to the model. Is this computer online?";
const OUT: &str = "You're signed out.";
const OUT_OF: &str = "You're signed out of ";

/// Whether one of these two was said.
fn is_out(words: &str) -> bool {
    let words = words.replacen("You are", "You're", 1);
    words == OUT || words.starts_with(OUT_OF)
}

/// The number of a server where it only stands in words: "503 service unavailable", "API error (status 429 ..".
fn answered(said: &str) -> Option<u64> {
    let before = ["", "status", "error", "code", "http"];
    let mut last = "";
    said.split(|it: char| !it.is_alphanumeric()).filter(|it| !it.is_empty()).find_map(|word| {
        let is = before.contains(&std::mem::replace(&mut last, word));
        word.parse().ok().filter(|it| is && (400..600).contains(it))
    })
}

impl Reason {
    /// `status`: what the server answered, where the program tells. `said`: the name that it has for the error, and its words.
    pub fn of(status: Option<u64>, said: &str) -> Self {
        let low = said.to_lowercase().replace('\u{2019}', "'");
        // What kept it from making room is what one has to know.
        if let Some((_, why)) = low.split_once("automatic compaction failed:") {
            let why = Self::of(None, why);
            return if why == Self::Other { Self::TooLong } else { why };
        }
        let has = |all: &[&str]| all.iter().any(|it| low.contains(it));
        let status = status.or_else(|| answered(&low));
        match status {
            _ if has(&[
                "usage limit",
                "usage_limit",
                "usagelimit",
                "quota",
                "hit your session limit",
                "hit your weekly limit",
            ]) =>
            {
                Self::Limit
            }
            Some(413) => Self::TooLong,
            _ if status != Some(429) && has(&TOO_LONG) => Self::TooLong,
            _ if status == Some(529) || has(&["overload", "at capacity", "high demand"]) => Self::Overloaded,
            _ if status == Some(429) || has(&["rate limit", "rate_limit", "too many requests"]) => Self::TooMany,
            _ if decisions::other_account(said) || said == decisions::ANOTHER_ACCOUNT => Self::OtherAccount,
            _ if has(&["requires a newer version", "not supported in this version", "to the latest version"]) => {
                Self::Newer
            }
            _ if has(&["issue with the selected model", "model is not supported when using"])
                || [NO_MODEL, NO_MODEL_OLD].contains(&said) =>
            {
                Self::NoModel
            }
            _ if decisions::no_plan(said) => Self::NoPlan,
            _ if has(&["run /login", "claude auth login"]) => Self::SignedOut,
            // A key that somebody gave it in another way is no sign-in: what is said of it is right as it is.
            _ if is_out(said) || ended(said).is_some() => Self::SignedOut,
            _ if has(&["api key", "api_key", "apikey"]) => Self::Other,
            _ if status == Some(401) || has(&SIGNED_OUT) => Self::SignedOut,
            None | Some(400 | 422) if has(&TOOL) => Self::Other,
            None | Some(400 | 422) if has(&FILE) => Self::File,
            None | Some(400 | 422) if has(&HISTORY) => Self::History,
            // Before the connection: what broke off in the middle may have done something already.
            _ if has(&SILENT) && !has(&["error sending request"]) => Self::Silent,
            Some(500..) => Self::Server,
            _ if has(&["server_error", "server error"]) => Self::Server,
            _ if has(&[
                "unable to connect to api",
                "check your internet connection",
                "error sending request",
                "due to network issues",
            ]) || said == OFFLINE =>
            {
                Self::Offline
            }
            _ => Self::Other,
        }
    }

    /// The same of a request that its program sends again by itself. That it was one to the model is certain there, so a
    /// word about the connection is enough.
    pub fn of_again(status: Option<u64>, said: &str) -> Self {
        let low = said.to_lowercase();
        match Self::of(status, said) {
            Self::Other if status.or_else(|| answered(&low)).is_none() => {
                let lost = ["connect", "network", "socket", "fetch failed"].iter().any(|it| low.contains(it));
                if lost { Self::Offline } else { Self::Other }
            }
            it => it,
        }
    }

    /// In two or three words, for the line of one that is asked again. Nothing where it says nothing new.
    pub fn short(self) -> &'static str {
        match self {
            Self::Limit => "Limit reached",
            Self::Overloaded => "Overloaded",
            Self::TooMany => "Too many requests",
            Self::Server => "Server error",
            Self::Offline => "Connection lost",
            _ => "",
        }
    }

    /// The one line that a person reads. `label`: of the agent. `said`: the words of its program.
    pub fn says(self, label: &str, said: &str) -> String {
        let low = said.to_lowercase();
        let has = |all: &[&str]| all.iter().any(|it| low.contains(it));
        match self {
            Self::TooLong => format!("This session is too long for {label}."),
            Self::History => format!("{label} couldn't read this session's history."),
            Self::File => format!("{label} couldn't read this file."),
            Self::Silent => "The response broke off.".into(),
            Self::SignedOut => match ended(said) {
                Some(plan) => format!("{OUT_OF}{}.", crate::service(plan)),
                None if is_out(said) => said.into(),
                // Whether somebody was signed in before it does not say.
                None if has(&["run /login", "auth login", "not logged in", "not signed in", "isn't signed in"])
                    && !has(&["expired", "revoked"]) =>
                {
                    OUT.into()
                }
                None => format!("Your {} sign-in expired.", label.split(' ').next().unwrap_or(label)),
            },
            Self::NoModel => NO_MODEL.into(),
            Self::Offline => OFFLINE.into(),
            Self::OtherAccount => decisions::ANOTHER_ACCOUNT.into(),
            _ => plainly(said),
        }
    }
}

/// Whether its program says that the memory of this session is as short as it gets.
pub fn is_short(said: &str) -> bool {
    let low = said.to_lowercase();
    let all = [
        "not enough messages to compact",
        "no messages to compact",
        "nothing to compact",
        "already compacted",
        "too little in it",
    ];
    all.iter().any(|it| low.contains(it))
}

/// The plan whose sign-in is over, as OMP says that. Of a key that one gave it in another way these words are right.
fn ended(words: &str) -> Option<&str> {
    let plan = words.strip_prefix("No API key found for ")?.split_whitespace().next()?;
    plan.strip_suffix('.').filter(|plan| crate::has_sign_in(plan))
}

/// What a program says of something that went wrong, as it may stand where others look on: without addresses, accounts, keys
/// and the folder of a person. What is short and in plain words stays as it is.
pub fn plainly(said: &str) -> String {
    // The body of an answer. What it says stands in there, and around it numbers.
    let body = said.find('{').and_then(|at| {
        let whole: Value = serde_json::Deserializer::from_str(&said[at..]).into_iter().next()?.ok()?;
        let says = whole["error"]["message"].as_str().or(whole["message"].as_str())?;
        Some(format!("{}{says}", &said[..at]))
    });
    let said = by_name(&at_home(body.as_deref().unwrap_or(said)));
    let (mut out, mut before) = (String::with_capacity(said.len()), String::new());
    for word in said.split_inclusive(char::is_whitespace) {
        let bare = word.trim_end();
        let at_home = homeless(bare);
        let bare = at_home.as_deref().unwrap_or(bare);
        let core = bare.trim_matches(|c: char| !c.is_alphanumeric() && !"/~".contains(c));
        let hides = is_private(core) || before == "bearer" && core.len() > 7;
        match hides.then(|| bare.find(core)).flatten() {
            Some(at) => {
                out.push_str(&bare[..at]);
                out.push_str("***");
                out.push_str(&bare[at + core.len()..]);
            }
            None => out.push_str(bare),
        }
        out.push_str(&word[word.trim_end().len()..]);
        before = core.to_lowercase();
    }
    out
}

const HOMES: [&str; 3] = ["/Users/", "/home/", "\\Users\\"];

/// The folder of a person itself has nothing but their name, and a name can be of two words. What lies in it is called by its
/// own name afterwards.
fn at_home(said: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(said.len()), said);
    while let Some((at, home)) = HOMES.iter().filter_map(|it| Some((rest.find(it)?, it.len()))).min() {
        let (before, after) = (&rest[..at], &rest[at + home..]);
        let word =
            |from: &str| from.find(|c: char| c.is_whitespace() || "/\\'\"`<>|&;:,()".contains(c)).unwrap_or(from.len());
        let (first, mut end) = (word(after), word(after));
        // The next words belong to it when they begin large.
        while let Some(more) = after[end..].strip_prefix(' ').filter(|it| it.starts_with(char::is_uppercase)) {
            end += 1 + word(more);
        }
        let inside = after[end..].strip_prefix(['/', '\\']).is_some_and(|it| it.starts_with(char::is_alphanumeric));
        if inside && end == first {
            out.push_str(&rest[..at + home + end]);
        } else {
            let drive = before.strip_suffix(':').filter(|it| it.ends_with(|c: char| c.is_ascii_alphabetic()));
            out.push_str(drive.map_or(before, |it| &it[..it.len() - 1]));
            out.push('~');
            // A full stop behind it is none of the name.
            let name = after[..end].trim_end_matches('.');
            out.push_str(&after[name.len()..end]);
        }
        rest = &after[end..];
    }
    out + rest
}

/// A path without the name of whoever's folder it lies in: `~/shop/main.rs`.
fn homeless(word: &str) -> Option<String> {
    let (at, home) = HOMES.iter().find_map(|it| Some((word.find(it)?, it.len())))?;
    let after = &word[at + home..];
    let end = after.find(['/', '\\']).unwrap_or_else(|| after.trim_end_matches(|c: char| !c.is_alphanumeric()).len());
    // "C:" stands before it on Windows.
    let front =
        word[..at].strip_suffix(':').map_or(&word[..at], |it| it.trim_end_matches(|c: char| c.is_ascii_alphabetic()));
    Some(format!("{front}~{}", &after[end..]))
}

/// An address, an account, a key or the number of a request. The name of a model is long too, and has no such piece in it.
fn is_private(word: &str) -> bool {
    const KEYS: [&str; 8] = ["sk-", "xai-", "ghp_", "gho_", "github_pat_", "AIza", "eyJ", "req_"];
    let mixed = |it: &str| it.bytes().any(|b| b.is_ascii_digit()) && it.bytes().any(|b| b.is_ascii_alphabetic());
    let number = |it: &str| it.len() >= 9 && it.bytes().all(|b| b.is_ascii_digit());
    word.contains("://")
        || word.split_once('@').is_some_and(|(who, at)| !who.is_empty() && at.contains('.'))
        || KEYS.iter().any(|it| word.contains(it) && word.len() > it.len() + 4)
        || word.split(|c: char| !c.is_ascii_alphanumeric()).any(|it| it.len() >= 16 && mixed(it) || number(it))
        || word.len() == 36 && word.split('-').map(str::len).eq([8, 4, 4, 4, 12])
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn each_line_of_a_program_has_one_reason() {
        for (status, said, is) in [
            (None, "Prompt is too long", Reason::TooLong),
            (None, "Prompt is too long \u{b7} automatic compaction failed: Login expired", Reason::SignedOut),
            (None, "Prompt is too long \u{b7} automatic compaction failed: odd", Reason::TooLong),
            (Some(429), "input is too long, too many requests", Reason::TooMany),
            (Some(413), "", Reason::TooLong),
            (Some(401), "", Reason::SignedOut),
            (None, "Invalid API key \u{b7} Please run /login", Reason::SignedOut),
            (Some(401), "Incorrect API key provided", Reason::Other),
            (None, "Grok Build isn't signed in. Sign in with its own app, then try again.", Reason::SignedOut),
            (Some(403), "Forbidden", Reason::Other),
            (None, "No API key found for my-own.\n\nUse /login, set an API key", Reason::Other),
            (None, "No API key found for anthropic.\n\nUse /login", Reason::SignedOut),
            (Some(400), "orphaned tool_result", Reason::History),
            (Some(500), "tool_result", Reason::Server),
            (None, "stream disconnected before completion: error sending request", Reason::Offline),
            (None, "API Error: Connection lost mid-response.", Reason::Silent),
            (Some(529), "overloaded", Reason::Overloaded),
            (None, "429 usage_limit_reached", Reason::Limit),
            (None, "Your organization does not have access to Claude", Reason::NoPlan),
            (None, "There is an issue with the selected model", Reason::NoModel),
            (None, "Could not connect to the server of the tools", Reason::Other),
            (None, "", Reason::Other),
        ] {
            assert_eq!(Reason::of(status, said), is, "{status:?} {said}");
        }
    }

    /// A store that an engine before 0.0.15 wrote, and a computer with an older Nova.
    #[test]
    fn what_nova_said_of_it_before_has_the_same_reason_as_what_it_says_now() {
        for (before, now, is) in [
            ("Your plan does not open this model, or it is gone.", NO_MODEL, Reason::NoModel),
            ("No connection to the model. Is this computer online?", OFFLINE, Reason::Offline),
            ("You are signed out.", OUT, Reason::SignedOut),
            ("You are signed out of Grok.", "You're signed out of Grok.", Reason::SignedOut),
        ] {
            assert_eq!([before, now].map(|it| Reason::of(None, it)), [is; 2], "{before}");
            assert_eq!(is.says("Codex", now), now);
        }
    }

    /// A fresh start because of it costs the session what it knew, so the name of a file is not enough. Whether the file came
    /// with the message or lies in what was said before, only the engine knows.
    #[test]
    fn a_picture_or_a_pdf_that_was_refused_is_about_a_file() {
        for said in [
            "PDF too large (max 100 pages, 20MB). Try reading the file a different way",
            "PDF is password protected. Try using a CLI tool to extract or convert the PDF.",
            "The PDF file was not valid. Try converting it to text first (e.g., pdftotext).",
            "400 Could not process image",
            "an image in the conversation could not be processed",
        ] {
            assert_eq!(Reason::of(None, said), Reason::File, "{said}");
            assert_eq!(Reason::File.says("Codex", said), "Codex couldn't read this file.");
        }
        for said in ["Could not open report.pdf", "pdftoppm is not installed. Install poppler-utils"] {
            assert_eq!(Reason::of(None, said), Reason::Other, "{said}");
        }
    }

    /// That tool is connected by the person, and a fresh start would have it again. They need its name.
    #[test]
    fn a_tool_that_the_model_does_not_take_is_nothing_of_the_history() {
        for said in [
            "tools.14.custom.input_schema: JSON schema is invalid. tool_use is not possible",
            "Invalid schema for function 'shop_find': array schema missing items",
        ] {
            assert_eq!(Reason::of(Some(400), said), Reason::Other, "{said}");
            assert_eq!(Reason::Other.says("Codex", said), said);
        }
    }

    /// Only that one is helped by a fresh start. Whatever else keeps it from making room is over in a while.
    #[test]
    fn an_agent_that_can_make_no_room_says_so() {
        for said in
            ["Not enough messages to compact.", "Nothing to compact (session too small)", "There is too little in it."]
        {
            assert!(is_short(said), "{said}");
        }
        for said in ["Unable to connect to API", "Overloaded", "Error during compaction: it broke", ""] {
            assert!(!is_short(said), "{said}");
        }
    }

    #[test]
    fn what_a_program_says_keeps_its_sense_and_loses_who_it_is_about() {
        for (said, is) in [
            ("The server is down. Try again.", "The server is down. Try again."),
            (
                "Model not found: openai-codex/gpt-6.1-sol-20261101",
                "Model not found: openai-codex/gpt-6.1-sol-20261101",
            ),
            ("Signed in as ann@example.com, not you", "Signed in as ***, not you"),
            ("See https://a.example/b?c=d.", "See ***."),
            ("Look in /Users/ann now", "Look in ~ now"),
            ("No access to C:\\Users\\Ann Lee", "No access to ~"),
            ("No access to 'C:\\Users\\Ann Lee\\shop'.", "No access to '~\\shop'."),
            ("/home/ann", "~"),
            ("C:\\Users\\ann is full", "~ is full"),
            ("open '/Users/ann/': no", "open '~/': no"),
            ("It is file:///Users/ann.", "It is ***."),
            ("open '/home/ann/shop/a.rs': no", "open 'a.rs': no"),
            ("at C:\\Users\\ann\\shop.", "at shop."),
            ("Bearer abcdefgh is wrong", "Bearer *** is wrong"),
            ("400 {\"error\":{\"message\":\"No.\"},\"request_id\":\"req_12345\"}", "400 No."),
            ("{not json", "{not json"),
            ("a\n  b", "a\n  b"),
        ] {
            assert_eq!(plainly(said), is, "{said}");
            assert_eq!(plainly(is), is, "once more");
        }
    }

    /// An engine from before passes over it, and this one over what a later one knows.
    #[test]
    fn a_reason_that_nobody_knows_yet_is_read() {
        assert_eq!(serde_json::from_str::<Reason>("\"later\"").unwrap(), Reason::Other);
    }

    /// What Claude Code says when it could not make its memory shorter.
    #[test]
    fn what_keeps_claude_code_from_compacting_has_its_name() {
        for (said, reason) in [
            (
                "Error during compaction: Compaction interrupted \u{b7} This may be due to network issues \u{2014} please try again.",
                Reason::Offline,
            ),
            ("Error during compaction: You've hit your session limit \u{b7} resets 3:45pm", Reason::Limit),
            ("You've hit your weekly limit \u{b7} resets Monday", Reason::Limit),
            ("Conversation too long. Press esc twice to go up a few messages and try again.", Reason::TooLong),
            ("The conversation could not be reduced below the context limit", Reason::TooLong),
            ("Error during compaction: it broke", Reason::Other),
        ] {
            assert_eq!(Reason::of(None, said), reason, "{said}");
        }
        assert!(is_short("No messages to compact") && is_short("Already compacted"));
    }
}
