//! What the maker of a model writes for its own program alone: a kind, its values and an end, between letters that no font
//! has, like `genui {"type":"DisplayAutomation"}` for a card that only ChatGPT draws. Nobody else can read or use it.

use std::borrow::Cow;

/// Where one begins.
pub const BEGINS: char = '\u{e200}';
const ENDS: char = '\u{e201}';
const PARTS: char = '\u{e202}';

/// The words without them. Of one that is not whole yet, where it begins in `text`: what stands before it can go.
pub fn out(text: &str) -> (Cow<'_, str>, Option<usize>) {
    if !text.contains(BEGINS) {
        return (Cow::Borrowed(text), None);
    }
    let (mut said, mut at) = (String::new(), 0);
    while let Some(begin) = text[at..].find(BEGINS).map(|it| at + it) {
        said += &text[at..begin];
        let Some(end) = text[begin..].find(ENDS).map(|it| begin + it) else { return (Cow::Owned(said), Some(begin)) };
        said += &reads(&text[begin + BEGINS.len_utf8()..end]);
        at = end + ENDS.len_utf8();
    }
    (Cow::Owned(said + &text[at..]), None)
}

/// Only a place or a person has a name in it that belongs to the sentence.
fn reads(mark: &str) -> String {
    let values = mark
        .strip_prefix("entity")
        .and_then(|it| serde_json::from_str::<Vec<serde_json::Value>>(it.trim_start_matches(PARTS)).ok());
    values.and_then(|it| Some(it.get(1)?.as_str()?.to_owned())).unwrap_or_default()
}

/// The same for words that come piece by piece, each stretch of them for itself.
#[derive(Default)]
pub struct Marks(Option<(String, String)>);

impl Marks {
    /// Something of it was held back, until it is whole.
    pub fn waits(&self) -> bool {
        self.0.is_some()
    }

    pub fn join(&mut self, part: &str, more: String) -> String {
        let waits = self.0.take().filter(|(of, _)| of == part).map(|(_, waits)| waits);
        if waits.is_none() && !more.contains(BEGINS) {
            return more;
        }
        let all = waits.unwrap_or_default() + &more;
        let (said, open) = out(&all);
        self.0 = open.map(|at| (part.into(), all[at..].into()));
        said.into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: &str = "Keep it open.\n\n\u{e200}genui\u{e202}{\"type\":\"DisplayAutomation\"}\u{e201}\nDone\u{e200}cite\u{e202}turn0search3\u{e201}, says \u{e200}entity\u{e202}[\"city\",\"Porto\",\"in Portugal\"]\u{e201}.";
    const SAID: &str = "Keep it open.\n\n\nDone, says Porto.";

    #[test]
    fn what_only_the_makers_own_program_draws_is_not_said() {
        assert_eq!(out(CARD), (SAID.into(), None));
        assert_eq!(out("Plain é words"), ("Plain é words".into(), None));
        assert_eq!(out("Now \u{e200}genui\u{e202}{"), ("Now ".into(), Some(4)));
    }

    #[test]
    fn however_the_pieces_are_cut_nothing_of_it_is_seen_on_the_way() {
        let letters: Vec<char> = CARD.chars().collect();
        for size in 1..letters.len() {
            let (mut marks, mut said) = (Marks::default(), String::new());
            for piece in letters.chunks(size) {
                said += &marks.join("a", piece.iter().collect());
                assert!(SAID.starts_with(&said), "{size}: {said:?}");
            }
            assert_eq!(said, SAID, "in pieces of {size}");
        }
        let mut marks = Marks::default();
        assert_eq!(
            marks.join("a", "x\u{e200}genui".into()) + &marks.join("b", "next".into()),
            "xnext",
            "one that never ends"
        );
    }
}
