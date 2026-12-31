//! What one looks at over the talk: a copy that somebody put into the room, or a file that an agent named. One at a time,
//! and kept outside the desk, the saved page and later redraws.
use super::Action;
use nova_desk::{Desk, Is, Reach, words};
use nova_model::{
    Down, FilePiece, Get, Got, ItemId, No, NoCode, ThingId, Up,
    changes::{AskChanges, GotChanges, Holds, Paper},
    files::FileKind,
    rooms::SharedIs,
};
use serde_json::{Value, json};

/// The desk numbers its own questions from one, the wake check uses zero.
const COPIES: u64 = 1 << 41;
/// As large as a picture of an answer comes over the link for the whole screen, in dots.
const SCREEN: [u32; 2] = [2_400, 1_560];
/// More than anybody reads on a phone.
const WORDS: usize = 200_000;

enum Asked {
    Copy(ThingId, ItemId),
    /// As the agent wrote it, and the line it spoke of.
    File(ThingId, Option<u32>),
    /// A picture that an answer names, by the same question as the small one in its place: so it is the same picture.
    Shot(ThingId, String),
}

/// A talk can stay in front after a different computer takes over the link.
pub(super) fn on_page(desk: &Desk, thread: ThingId) -> bool {
    desk.front().thing() == Some(thread) && desk.road_of(thread) == Some("web")
}

impl Asked {
    /// It can still be looked at.
    fn stands(&self, desk: &Desk) -> bool {
        let (Self::Copy(thread, _) | Self::File(thread, _) | Self::Shot(thread, _)) = *self;
        if !on_page(desk, thread) || desk.computer_at("web").is_none_or(|c| c.reach != Reach::Here) {
            return false;
        }
        let Self::Copy(_, item) = *self else { return desk.nova().is_some() };
        let open = |is| matches!(is, Is::Shared(it) if it.id == item && it.open && it.is != SharedIs::Terminal);
        desk.around(thread).loaded && desk.room(thread).is_some() && desk.talk(thread).any(|row| open(row.is))
    }
}

#[derive(Default)]
pub struct Reading {
    waiting: Option<(u32, Asked)>,
    /// The picture is not made smaller there, so it is read as a file.
    then: Option<Up>,
    reply: Option<Value>,
}

impl Reading {
    pub fn ask(&mut self, desk: &Desk, message: &str) -> Option<Up> {
        let (request, asked, get) = match serde_json::from_str(message).ok()? {
            Action::Read { thread, item, request } => {
                (request, Asked::Copy(thread, item), Get::Shared { thing: thread, id: item })
            }
            Action::Look { thread, file, request, shot: Some(true) } => {
                let name = words::file_link(&file).0;
                let get = Get::Picture { thing: thread, name: name.clone(), dots: SCREEN };
                (request, Asked::Shot(thread, name), get)
            }
            Action::Look { thread, file, request, .. } => {
                let (path, line) = words::file_link(&file);
                (request, Asked::File(thread, line), Get::Changes(AskChanges::File { thing: thread, path }))
            }
            _ => return None,
        };
        if !asked.stands(desk) {
            return None;
        }
        *self = Self { waiting: Some((request, asked)), ..Self::default() };
        Some(Up::Get { id: COPIES + u64::from(request), get })
    }

    /// What is to be asked after an answer.
    pub fn then(&mut self) -> Option<Up> {
        self.then.take()
    }

    pub fn hear(&mut self, down: &Down) -> bool {
        if matches!(down, Down::Bye { .. }) {
            *self = Self::default();
        }
        let Down::Got { id, got } = down else { return false };
        if !(COPIES..=COPIES + u64::from(u32::MAX)).contains(id) {
            return false;
        }
        if let Some((request, asked)) = &self.waiting
            && *id == COPIES + u64::from(*request)
        {
            if let Asked::Shot(thing, name) = asked {
                let path = match got {
                    // It says which one it is, wherever a file of this name lies too.
                    Ok(Got::File(FilePiece { piece, path, .. })) if piece.is_empty() => Some(path),
                    // An engine from before the question for a picture.
                    Err(No { code: NoCode::Invalid, .. }) => Some(name),
                    _ => None,
                };
                if let Some(path) = path.cloned() {
                    let (thing, request) = (*thing, *request);
                    self.then = Some(Up::Get { id: *id, get: Get::Changes(AskChanges::File { thing, path }) });
                    self.waiting = Some((request, Asked::File(thing, None)));
                    return true;
                }
            }
            let mut reply = match (got, asked) {
                (Ok(Got::Shared(words)), Asked::Copy(..)) => json!({"text":words}),
                (Ok(Got::Changes(GotChanges::File(it))), Asked::File(_, line)) => file(it, *line),
                (Ok(Got::File(it)), Asked::Shot(..)) => json!({"picture":it.piece}),
                (Err(no), Asked::File(..) | Asked::Shot(..)) => json!({"says":no.words}),
                _ => json!({"text":null}),
            };
            reply["request"] = json!(request);
            self.reply = Some(reply);
        }
        true
    }

    pub fn take(&mut self, desk: &Desk) -> Option<Value> {
        if !self.waiting.as_ref()?.1.stands(desk) {
            *self = Self::default();
            return None;
        }
        let reply = self.reply.take()?;
        self.waiting = None;
        Some(reply)
    }
}

pub(super) fn file(it: &Paper, line: Option<u32>) -> Value {
    let (kind, end) = (FileKind::of(&it.path), it.inside.floor_char_boundary(WORDS));
    let (text, says) =
        (&it.inside[..end], (end < it.inside.len()).then_some("This is its beginning. The rest is on the computer."));
    match (it.holds, kind) {
        (Holds::Picture, _) => json!({"picture":it.inside}),
        (Holds::Text, FileKind::Picture) => json!({"drawing":it.inside}),
        (Holds::Text, FileKind::Markdown) => json!({"html":super::talk::read(text, false), "says":says}),
        // A page is seen, unless somebody asks for a line of it.
        (Holds::Text, FileKind::Page) if line.is_none() => json!({"page":text, "says":says}),
        (Holds::Text, _) => json!({"text":text, "line":line, "says":says}),
        (Holds::Large, _) => json!({"says":"This file is too large for the phone."}),
        _ => json!({"says":"This kind of file opens on the computer."}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_latest_press_can_receive_a_shared_copy() {
        let thread = ThingId(Default::default());
        let item = ItemId(Default::default());
        let press = |request| json!({"action":"read","thread":thread,"item":item,"request":request}).to_string();
        let reply = |id| Down::Got { id, got: Ok(Got::Shared("Old map".into())) };
        let desk = Desk::open(Vec::new(), 0, [1; 16]);
        let mut copy = Reading::default();
        assert!(copy.ask(&desk, &press(1)).is_none(), "no such card here");
        copy.waiting = Some((2, Asked::Copy(thread, item)));
        assert!(!copy.hear(&reply(0)), "leave the wake check alone");
        assert!(!copy.hear(&reply(1)), "leave a desk reply alone");
        assert!(copy.hear(&reply(COPIES + 1)));
        assert!(copy.reply.is_none(), "the first press has gone");
        assert!(copy.hear(&reply(COPIES + 2)));
        assert_eq!(copy.reply.as_ref().unwrap()["text"], "Old map");
        assert!(copy.take(&desk).is_none(), "the card has gone before drawing");
        assert!(copy.waiting.is_none() && copy.reply.is_none());
        copy.waiting = Some((3, Asked::Copy(thread, item)));
        assert!(!copy.hear(&Down::Bye { words: "Away".into() }));
        assert!(copy.hear(&reply(COPIES + 3)));
        assert!(copy.waiting.is_none() && copy.reply.is_none(), "a reply from before the break");
    }

    /// By the same question as the small one. What is not made smaller there is read as the file that the engine found, and
    /// from an engine before that question by its name.
    #[test]
    fn a_picture_of_an_answer_that_is_not_made_smaller_is_read_as_that_file() {
        let thread = ThingId(Default::default());
        let id = COPIES + 4;
        let piece =
            |piece: &str| FilePiece { path: "/work/a.gif".into(), written: 0, size: 3, at: 0, piece: piece.into() };
        let waits = || Reading { waiting: Some((4, Asked::Shot(thread, "a.gif".into()))), ..Reading::default() };
        let old = No { code: NoCode::Invalid, words: "What is this?".into() };
        for (got, wants) in [(Ok(Got::File(piece(""))), "/work/a.gif"), (Err(old), "a.gif")] {
            let mut it = waits();
            assert!(it.hear(&Down::Got { id, got }) && it.reply.is_none());
            let Some(Up::Get { id: again, get: Get::Changes(AskChanges::File { path, .. }) }) = it.then() else {
                panic!("nothing is asked")
            };
            assert_eq!((again, &*path), (id, wants));
            assert!(it.then().is_none(), "once");
            let paper = Paper { path, holds: Holds::Picture, inside: "AAAA".into(), ..Paper::default() };
            assert!(it.hear(&Down::Got { id, got: Ok(Got::Changes(GotChanges::File(Box::new(paper)))) }));
            assert_eq!(it.reply.unwrap()["picture"], "AAAA");
        }
        let mut it = waits();
        assert!(it.hear(&Down::Got { id, got: Ok(Got::File(piece("BBBB"))) }) && it.then().is_none());
        assert_eq!(it.reply.unwrap(), json!({"picture":"BBBB", "request":4}));
    }

    #[test]
    fn a_file_is_shown_as_what_it_is() {
        let of = |path: &str, holds, inside: &str| {
            file(&Paper { path: path.into(), holds, inside: inside.into(), ..Paper::default() }, Some(7))
        };
        assert_eq!(of("reports/a.md", Holds::Text, "# Who")["html"], json!(["<h1>Who</h1>\n"]));
        assert_eq!(of("a.png", Holds::Picture, "aGk=")["picture"], "aGk=");
        assert_eq!(of("a.svg", Holds::Text, "<svg/>")["drawing"], "<svg/>");
        let page =
            Paper { path: "shop.html".into(), holds: Holds::Text, inside: "<h1>Shop</h1>".into(), ..Paper::default() };
        assert_eq!(file(&page, None)["page"], "<h1>Shop</h1>");
        assert_eq!(file(&page, Some(1))["text"], "<h1>Shop</h1>", "who asks for a line wants its words");
        let code = of("src/pay.ts", Holds::Text, "<b>pay</b>");
        assert_eq!((&code["text"], &code["line"], &code["says"]), (&json!("<b>pay</b>"), &json!(7), &Value::Null));
        let long = of("all.log", Holds::Text, &"ä".repeat(WORDS));
        assert!(long["text"].as_str().unwrap().len() <= WORDS && long["says"].is_string());
        assert!(
            of("a.zip", Holds::Binary, "")["says"].is_string() && of("a.png", Holds::Large, "")["says"].is_string()
        );
    }
}
