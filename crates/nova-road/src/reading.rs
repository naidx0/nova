//! What one looks at over the talk: a copy that somebody put into the room, or a file that an agent named. One at a time,
//! and kept outside the desk, the saved page and later redraws.
use super::Action;
use nova_desk::{Desk, Is, Reach, words};
use nova_model::{
    Down, Get, Got, ItemId, ThingId, Up,
    changes::{AskChanges, GotChanges, Holds, Paper},
    files::FileKind,
    rooms::SharedIs,
};
use serde_json::{Value, json};

/// The desk numbers its own questions from one, the wake check uses zero.
const COPIES: u64 = 1 << 41;
/// More than anybody reads on a phone.
const WORDS: usize = 200_000;

enum Asked {
    Copy(ThingId, ItemId),
    /// As the agent wrote it, and the line it spoke of.
    File(ThingId, Option<u32>),
}

/// A talk can stay in front after a different computer takes over the link.
pub(super) fn on_page(desk: &Desk, thread: ThingId) -> bool {
    desk.front().thing() == Some(thread) && desk.road_of(thread) == Some("web")
}

impl Asked {
    /// It can still be looked at.
    fn stands(&self, desk: &Desk) -> bool {
        let (Self::Copy(thread, _) | Self::File(thread, _)) = *self;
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
    reply: Option<Value>,
}

impl Reading {
    pub fn ask(&mut self, desk: &Desk, message: &str) -> Option<Up> {
        let (request, asked, get) = match serde_json::from_str(message).ok()? {
            Action::Read { thread, item, request } => {
                (request, Asked::Copy(thread, item), Get::Shared { thing: thread, id: item })
            }
            Action::Look { thread, file, request } => {
                let (path, line) = words::file_link(&file);
                (request, Asked::File(thread, line), Get::Changes(AskChanges::File { thing: thread, path }))
            }
            _ => return None,
        };
        if !asked.stands(desk) {
            return None;
        }
        (self.waiting, self.reply) = (Some((request, asked)), None);
        Some(Up::Get { id: COPIES + u64::from(request), get })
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
            let mut reply = match (got, asked) {
                (Ok(Got::Shared(words)), Asked::Copy(..)) => json!({"text":words}),
                (Ok(Got::Changes(GotChanges::File(it))), Asked::File(_, line)) => file(it, *line),
                (Err(no), Asked::File(..)) => json!({"says":no.words}),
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
