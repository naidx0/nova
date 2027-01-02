//! What somebody typed. A word that nobody knows is said back, and nothing is done.

use nova_model::{Rights, ThingId};
use std::path::PathBuf;

#[derive(Debug, PartialEq, Eq)]
pub struct Words {
    pub data: Option<PathBuf>,
    pub key: Option<PathBuf>,
    pub hears: Hears,
    pub does: Does,
}

/// How much of the work it waits for and says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hears {
    Nothing,
    Answer,
    All,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Does {
    Ask {
        name: String,
    },
    Start {
        folder: PathBuf,
        agent: String,
        model: Option<String>,
        effort: Option<String>,
        name: Option<String>,
        text: String,
        files: Vec<PathBuf>,
    },
    List,
    Follow {
        thing: ThingId,
    },
    Say {
        thing: ThingId,
        text: String,
        files: Vec<PathBuf>,
        now: bool,
    },
    Cancel {
        thing: ThingId,
    },
    /// What the person does about all of it, where no window is.
    Door(Door),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Door {
    Shows,
    Open(bool),
    /// To the one that shows these digits.
    Yes {
        code: String,
        may: Rights,
    },
    No {
        code: String,
    },
    /// The program of this name.
    May {
        name: String,
        may: Rights,
    },
    End {
        name: String,
    },
}

#[derive(Default)]
struct Flags {
    data: Option<PathBuf>,
    key: Option<PathBuf>,
    folder: Option<PathBuf>,
    files: Vec<PathBuf>,
    agent: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    name: Option<String>,
    may: Option<Rights>,
    follow: bool,
    wait: bool,
    now: bool,
}

/// What each word takes besides `--data`, `--key` and `--json`.
fn takes(word: &str) -> &'static [&'static str] {
    match word {
        "new" => &["--folder", "--agent", "--model", "--effort", "--name", "--file", "--follow", "--wait"],
        "say" => &["--file", "--now", "--follow", "--wait"],
        "door" => &["--may"],
        _ => &[],
    }
}

impl Words {
    pub fn of(args: Vec<String>) -> Result<Self, String> {
        let mut args = args.into_iter();
        let word = args.next().unwrap_or_default();
        let (mut flags, mut plain, mut only_plain) = (Flags::default(), vec![], false);
        while let Some(arg) = args.next() {
            if only_plain || !arg.starts_with("--") {
                plain.push(arg);
                continue;
            }
            if arg == "--" {
                only_plain = true;
                continue;
            }
            let (flag, with) = match arg.split_once('=') {
                Some((flag, with)) => (flag.to_owned(), Some(with.to_owned())),
                None => (arg, None),
            };
            if !["--data", "--key", "--json"].contains(&&*flag) && !takes(&word).contains(&&*flag) {
                return Err(format!("Unknown option for `{word}`: {flag}."));
            }
            if ["--json", "--follow", "--wait", "--now"].contains(&&*flag) {
                if with.is_some() {
                    return Err(format!("{flag} doesn't take a value."));
                }
                match &*flag {
                    "--follow" => flags.follow = true,
                    "--wait" => flags.wait = true,
                    "--now" => flags.now = true,
                    _ => {}
                }
                continue;
            }
            let Some(with) = with.or_else(|| args.next()).filter(|it| !it.is_empty()) else {
                return Err(format!("{flag} needs a value."));
            };
            match &*flag {
                "--data" => flags.data = Some(with.into()),
                "--key" => flags.key = Some(with.into()),
                "--folder" => flags.folder = Some(with.into()),
                "--file" => flags.files.push(with.into()),
                "--agent" => flags.agent = Some(with),
                "--model" => flags.model = Some(with),
                "--effort" => flags.effort = Some(with),
                "--may" => flags.may = Some(rights(&with)?),
                _ => flags.name = Some(with),
            }
        }
        if flags.follow && flags.wait {
            return Err("Use either --follow or --wait, not both.".into());
        }
        let hears = match (flags.follow, flags.wait) {
            (true, _) => Hears::All,
            (_, true) => Hears::Answer,
            _ => Hears::Nothing,
        };
        let does = does(&word, plain, &mut flags)?;
        Ok(Self { data: flags.data, key: flags.key, hears, does })
    }
}

fn does(word: &str, plain: Vec<String>, flags: &mut Flags) -> Result<Does, String> {
    let mut plain = plain.into_iter();
    let thing = |id: Option<String>| -> Result<ThingId, String> {
        let id = id.ok_or(format!("`{word}` needs a session ID. To see them: nova list."))?;
        // The link of a session that Nova copies is the same.
        id.trim_start_matches("nova://").parse().map(ThingId).map_err(|_| format!("{id} isn't a session ID."))
    };
    let text = |rest: Vec<String>| {
        let text = rest.join(" ");
        if text.trim().is_empty() {
            Err(format!("`{word}` needs a message, or - to read it from stdin."))
        } else {
            Ok(text)
        }
    };
    let does = match word {
        "ask" => Does::Ask { name: text(plain.by_ref().collect())? },
        "new" => Does::Start {
            folder: flags.folder.take().unwrap_or_else(|| ".".into()),
            agent: flags.agent.take().ok_or("Choose an agent with --agent.")?,
            model: flags.model.take(),
            effort: flags.effort.take(),
            name: flags.name.take(),
            text: text(plain.by_ref().collect())?,
            files: std::mem::take(&mut flags.files),
        },
        "list" => Does::List,
        "follow" => Does::Follow { thing: thing(plain.next())? },
        "say" => Does::Say {
            thing: thing(plain.next())?,
            text: text(plain.by_ref().collect())?,
            files: std::mem::take(&mut flags.files),
            now: flags.now,
        },
        "cancel" => Does::Cancel { thing: thing(plain.next())? },
        "door" => Does::Door(door(&mut plain, flags.may)?),
        _ => return Err(format!("Unknown command: {word:?}.")),
    };
    match plain.next() {
        Some(more) => Err(format!("Unknown argument for `{word}`: {more:?}.")),
        None => Ok(does),
    }
}

/// Each by the word that one types.
const RIGHTS: [(&str, Rights); 4] =
    [("read", Rights::Reads), ("ask", Rights::Asks), ("auto", Rights::Auto), ("all", Rights::All)];

pub fn rights(word: &str) -> Result<Rights, String> {
    let all = RIGHTS.map(|it| it.0).join(", ");
    RIGHTS.iter().find(|it| it.0 == word).map(|it| it.1).ok_or(format!("Choose one of: {all}."))
}

pub fn word_of(rights: Rights) -> &'static str {
    RIGHTS.iter().find(|it| it.1 == rights).map_or("ask", |it| it.0)
}

fn door(plain: &mut impl Iterator<Item = String>, may: Option<Rights>) -> Result<Door, String> {
    let does = plain.next();
    if may.is_some() && does.as_deref() != Some("yes") {
        return Err("--may only works with `door yes`.".into());
    }
    let mut next =
        |what: &str| plain.next().ok_or(format!("`door {}` needs {what}.", does.as_deref().unwrap_or_default()));
    Ok(match does.as_deref() {
        None => Door::Shows,
        Some("open") => Door::Open(true),
        Some("close") => Door::Open(false),
        // Without a word about it, it asks first.
        Some("yes") => Door::Yes { code: next("the four-digit code")?, may: may.unwrap_or(Rights::Asks) },
        Some("no") => Door::No { code: next("the four-digit code")? },
        Some("may") => Door::May { name: next("the name of a program")?, may: rights(&next("what it can do")?)? },
        Some("end") => Door::End { name: next("the name of a program")? },
        Some(other) => return Err(format!("Unknown argument for `door`: {other:?}.")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(all: &[&str]) -> Result<Words, String> {
        Words::of(all.iter().map(|it| (*it).into()).collect())
    }

    #[test]
    fn a_start_has_all_that_a_session_needs() {
        let words = of(&["new", "--agent=codex", "--model", "m", "--file", "a", "--file=b", "--wait", "fix", "it"]);
        let words = words.unwrap();
        assert_eq!(words.hears, Hears::Answer);
        let Does::Start { folder, agent, model, effort, name, text, files } = words.does else { panic!("no start") };
        assert_eq!((folder, &*agent, model.as_deref(), effort, name), (".".into(), "codex", Some("m"), None, None));
        assert_eq!((&*text, files), ("fix it", vec!["a".into(), "b".into()]));
    }

    #[test]
    fn behind_two_lines_everything_is_words() {
        let words = of(&["new", "--agent", "codex", "--", "--wait", "-"]).unwrap();
        assert!(matches!(words.does, Does::Start { text, .. } if text == "--wait -") && words.hears == Hears::Nothing);
    }

    #[test]
    fn what_makes_no_sense_is_said_and_not_done() {
        let id = "0190a000-0000-7000-8000-000000000001";
        for wrong in [
            &["new", "words"][..],
            &["new", "--agent", "codex"],
            &["new", "--agent", "codex", "--yolo", "words"],
            &["new", "--agent"],
            &["new", "--agent", "codex", "--follow", "--wait", "words"],
            &["new", "--agent", "codex", "--wait=1", "words"],
            &["list", "all"],
            &["list", "--now"],
            &["follow"],
            &["follow", "last"],
            &["cancel", id, id],
            &["say", id],
            &["say", id, " "],
            &["ask"],
            &["door", "yes"],
            &["door", "yes", "1234", "--may", "everything"],
            &["door", "may", "Editor"],
            &["door", "open", "1234"],
            &["door", "end", "Editor", "--may", "all"],
            &["serve"],
            &[],
        ] {
            assert!(of(wrong).is_err(), "{wrong:?}");
        }
        let yes = of(&["door", "yes", "1234"]).unwrap().does;
        assert_eq!(yes, Does::Door(Door::Yes { code: "1234".into(), may: Rights::Asks }));
        assert!(of(&["follow", &format!("nova://{id}")]).is_ok());
    }
}
