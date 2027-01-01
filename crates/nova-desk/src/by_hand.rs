//! Which words of a box the person typed there by hand. What was pasted, dropped, heard, filled in or brought back can be
//! anybody's, so only these can mean something that needs a yes. It is on no disk.

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ByHand {
    /// The words as this knows them. When others stand in the box, something else than a change put them there.
    text: String,
    /// From and to, in bytes, in order and apart.
    at: Vec<(usize, usize)>,
}

impl ByHand {
    /// `text` stands there now instead of `was`, and what is new in it is by hand or not.
    pub fn changes(&mut self, was: &str, text: &str, by_hand: bool) {
        if self.text != was {
            self.at.clear();
        }
        let long = |(c, _): (char, char)| c.len_utf8();
        let same = was.chars().zip(text.chars()).take_while(|(a, b)| a == b).map(long);
        let before: usize = same.sum();
        let same = was[before..].chars().rev().zip(text[before..].chars().rev()).take_while(|(a, b)| a == b).map(long);
        let after: usize = same.sum();
        let (gone, new) = (was.len() - after, text.len() - after);
        let front = self.at.iter().map(|it| (it.0, it.1.min(before)));
        let behind = self.at.iter().map(|it| (it.0.max(gone) - gone + new, it.1.max(gone) - gone + new));
        // More than a word at once is what an agent guessed and they only took.
        let by_hand = by_hand && !text[before..new].trim().contains(char::is_whitespace);
        let middle = by_hand.then_some((before, new));
        let mut at: Vec<(usize, usize)> = vec![];
        for it in front.chain(middle).chain(behind).filter(|it| it.0 < it.1) {
            match at.last_mut() {
                Some(last) if last.1 == it.0 => last.1 = it.1,
                _ => at.push(it),
            }
        }
        (self.at, self.text) = (at, text.into());
    }

    /// Of these words, which leave the box now. `guess`: an agent had them before, so as far as it goes they are not theirs.
    pub fn leaves(&mut self, text: &str, guess: Option<&str>) -> Vec<(usize, usize)> {
        let was = std::mem::take(self);
        if was.text != text {
            return vec![];
        }
        let from = guess.map_or(0, |it| if text.starts_with(it) { it.len() } else { 0 });
        let to = text.trim_end().len();
        was.at.into_iter().map(|it| (it.0.max(from), it.1.min(to))).filter(|it| it.0 < it.1).collect()
    }

    pub fn weighs(&self) -> usize {
        self.text.capacity() + self.at.capacity() * size_of::<(usize, usize)>()
    }
}
