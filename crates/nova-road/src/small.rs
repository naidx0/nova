//! The first looks of what was made, and the pictures that an answer names, small, as they come into sight. One after the other, so that the talk never waits long
//! behind them.
use super::reading;
use nova_desk::{Desk, words};
use nova_model::{
    Down, FilePiece, Get, Got, No, NoCode, ThingId, Up,
    changes::{AskChanges, GotChanges, Holds},
    files::FileKind,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::VecDeque;

/// A press reads no larger file, and of a drawing not even that: `nova-host`, `changes.rs`.
const READS: u64 = 8 << 20;
const DRAWS: u64 = 2 << 20;
const TOO_LARGE: &str = "Too large for the phone";
const PRESS: &str = "Large. Press to see it";
/// Beside those of `reading` and `prints`.
const SMALL: u64 = 1 << 43;

/// The row and the file in it, which came into sight.
#[derive(Deserialize)]
struct Sight {
    thread: ThingId,
    files: Vec<One>,
}

/// The row of the talk, the file in it, and for a picture of an answer how many dots its place has.
#[derive(Deserialize)]
struct One(String, String, #[serde(default)] Option<[u32; 2]>);

#[derive(Default)]
pub struct Small {
    /// The first of them is asked for.
    all: VecDeque<(ThingId, One)>,
    /// The engine there is from before the question for a picture. It has the look of a file.
    old: bool,
    asked: bool,
    count: u64,
    got: Vec<Value>,
}

impl Small {
    pub fn act(&mut self, desk: &Desk, message: &str) -> bool {
        let Ok(Sight { thread, files }) = serde_json::from_str(message) else { return false };
        if desk.nova().is_none() || !reading::on_page(desk, thread) {
            return false;
        }
        self.all.extend(files.into_iter().map(|it| (thread, it)));
        true
    }

    pub fn ask(&mut self) -> Option<Up> {
        let (thing, One(_, file, dots)) = self.all.front().filter(|_| !self.asked)?;
        (self.asked, self.count) = (true, self.count + 1);
        let (thing, name) = (*thing, words::file_link(file).0);
        let get = match dots.filter(|_| !self.old) {
            Some(dots) => Get::Picture { thing, name, dots },
            None => Get::Changes(AskChanges::Small { thing, path: name }),
        };
        Some(Up::Get { id: SMALL + self.count, get })
    }

    pub fn hear(&mut self, down: &Down) -> bool {
        if matches!(down, Down::Welcome { .. }) {
            self.old = false;
        }
        let Down::Got { id, got } = down else { return false };
        if *id == SMALL + self.count && self.asked {
            self.asked = false;
            let of_answer = self.all.front().is_some_and(|it| it.1.2.is_some());
            if of_answer && !self.old && matches!(got, Err(No { code: NoCode::Invalid, .. })) {
                self.old = true;
                return true;
            }
            let Some((thread, One(row, file, room))) = self.all.pop_front() else { return true };
            let mut it = match got {
                Ok(Got::Changes(GotChanges::File(it))) if !it.inside.is_empty() => reading::file(it, None),
                Ok(Got::File(FilePiece { piece, .. })) if !piece.is_empty() => json!({"picture":piece}),
                Ok(Got::File(it)) => {
                    let most = if file.to_ascii_lowercase().ends_with(".svg") { DRAWS } else { READS };
                    json!({"says":if it.size > most { TOO_LARGE } else { PRESS }})
                }
                // From an engine before the question for a picture: it is one, and nothing there makes it small.
                Ok(Got::Changes(GotChanges::File(it))) if of_answer && FileKind::of(&it.path) == FileKind::Picture => {
                    json!({"says":if it.holds == Holds::Large { TOO_LARGE } else { PRESS }})
                }
                Err(No { code: NoCode::Missing, .. }) if of_answer => json!({"says":"This picture is not there"}),
                // It knows better: the file can lie on a third computer.
                Err(no) if of_answer && !no.words.is_empty() => json!({"says":no.words}),
                _ if of_answer => json!({"says":"This cannot be shown as a picture"}),
                _ => json!({}),
            };
            (it["thread"], it["row"], it["file"]) = (json!(thread), json!(row), json!(file));
            if room.is_some() {
                it["room"] = json!(room);
            }
            self.got.push(it);
        }
        *id > SMALL
    }

    pub fn take(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.got)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_model::changes::Paper;

    fn got(small: &Small, got: Result<Got, No>) -> Down {
        Down::Got { id: SMALL + small.count, got }
    }

    /// What was made is asked for as before. A picture of an answer has its own question, and an engine that does not know
    /// it is asked for the look of the file.
    #[test]
    fn a_picture_of_an_answer_comes_for_its_place_also_from_an_engine_before_this() {
        let thread = ThingId(Default::default());
        let mut small = Small::default();
        let files = r#"[["1","a.png"],["2","b.png",[1080,540]],["2","c.png",[1080,540]],["2","d.png",[9,9]]]"#;
        let files: Vec<One> = serde_json::from_str(files).unwrap_or_default();
        assert_eq!(files.len(), 4);
        small.all.extend(files.into_iter().map(|it| (thread, it)));
        assert!(matches!(small.ask(), Some(Up::Get { get: Get::Changes(AskChanges::Small { .. }), .. })));
        assert!(small.ask().is_none(), "one after the other");
        let no = |code| Err(No { code, words: String::new() });
        assert!(small.hear(&got(&small, no(NoCode::Missing))));
        let Some(Up::Get { get: Get::Picture { name, dots, .. }, .. }) = small.ask() else { panic!("no picture") };
        assert_eq!((&*name, dots), ("b.png", [1_080, 540]));
        let piece = FilePiece { path: String::new(), written: 0, size: 3, at: 0, piece: "AAAA".into() };
        assert!(small.hear(&got(&small, Ok(Got::File(piece)))));
        assert!(small.ask().is_some() && small.hear(&got(&small, no(NoCode::Missing))));
        assert!(small.ask().is_some() && small.hear(&got(&small, no(NoCode::Invalid))));
        let Some(Up::Get { get: Get::Changes(AskChanges::Small { path, .. }), .. }) = small.ask() else {
            panic!("it is not asked another way")
        };
        assert_eq!(path, "d.png");
        assert!(small.hear(&got(&small, no(NoCode::Failed))) && small.ask().is_none());
        let all = small.take();
        let says: Vec<_> = all.iter().map(|it| it["says"].as_str().unwrap_or("")).collect();
        assert_eq!(says, ["", "", "This picture is not there", "This cannot be shown as a picture"]);
        assert_eq!((&all[1]["picture"], &all[1]["room"]), (&json!("AAAA"), &json!([1_080, 540])));
        assert!(all[0]["room"].is_null());
    }

    /// A good picture of a session that works on a third computer is not called none, and a press is promised only where
    /// it shows something.
    #[test]
    fn one_that_does_not_come_small_says_why() {
        let thread = ThingId(Default::default());
        let large =
            |size| Ok(Got::File(FilePiece { path: String::new(), written: 0, size, at: 0, piece: String::new() }));
        let elsewhere = Err(No { code: NoCode::Failed, words: "Its files lie on Attic.".into() });
        for (file, got, says) in [
            ("a.png", elsewhere, "Its files lie on Attic."),
            ("a.gif", large(5 << 20), "Large. Press to see it"),
            ("a.gif", large(9 << 20), "Too large for the phone"),
            ("a.svg", large(1 << 20), "Large. Press to see it"),
            ("a.svg", large(3 << 20), "Too large for the phone"),
        ] {
            let mut small = Small::default();
            small.all.push_back((thread, One("1".into(), file.into(), Some([9, 9]))));
            assert!(small.ask().is_some());
            let id = SMALL + small.count;
            assert!(small.hear(&Down::Got { id, got }));
            assert_eq!(small.take()[0]["says"], says, "{file}");
        }
        // An engine from before the question for a picture has only the look of a file, and that is empty for these.
        for (file, holds, says) in [
            ("a.gif", Holds::Picture, "Large. Press to see it"),
            ("a.svg", Holds::Text, "Large. Press to see it"),
            ("a.gif", Holds::Large, "Too large for the phone"),
            ("a.md", Holds::Text, "This cannot be shown as a picture"),
        ] {
            let mut small = Small { old: true, ..Small::default() };
            small.all.push_back((thread, One("1".into(), file.into(), Some([9, 9]))));
            assert!(small.ask().is_some());
            let paper = Paper { path: file.into(), holds, ..Paper::default() };
            assert!(small.hear(&got(&small, Ok(Got::Changes(GotChanges::File(Box::new(paper)))))));
            assert_eq!(small.take()[0]["says"], says, "{file}, {holds:?}");
        }
    }
}
