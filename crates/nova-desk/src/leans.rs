//! Whether words in a new tab are looked for on the web or are for an agent. In doubt they are for an agent. What the
//! person presses against that is remembered here and nowhere else, for words of that kind.

use nova_model::ThingId;
use serde::{Deserialize, Serialize};

use crate::Desk;

/// An order to somebody begins so.
const ORDERS: &str = " hello hi hey thanks ok yes no add ask audit build change check choose clean commit compare continue convert create debug delete deploy describe design do \
    draw edit explain find fix format give go help hold implement improve install let list look make merge move open optimize plan please \
    port pull push put read refactor release remove rename repair replace review rewrite run say see set ship show simplify sketch sort \
    split start stop summarize take tell test think tidy translate try turn undo update upgrade use wait walk write ";
/// And who says one of these talks about what is in front of them.
const OURS: &str = " we our ours us my mine this these it its here i can could should would code repo repository branch bug bugs crash file files \
    folder project app tests build commit doesn't isn't fails failed broken ";
/// Behind what is no question they tell how something is.
const IS: &str = " is are was does ";
const ASKS: &str = " who who's what what's when where where's which how ";
/// A name, or words to look for.
const FEW: usize = 4;
const QUESTION: usize = 9;
/// After so many presses against what it thought it thinks otherwise.
const TURNS: u8 = 2;

/// What the words look like. The number is their place in `Leans`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Sort {
    Order,
    Few,
    Question,
    Many,
}

/// How often the person pressed against each sort lately.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Leans([u8; 4]);

/// Only words that are for an agent: their sort does not turn.
fn sort(words: &str, projects: &[&str]) -> Option<Sort> {
    let low = words.trim().to_lowercase();
    if low.is_empty()
        || low.contains(['\n', '`', '@', '{', '\\'])
        || low.split_whitespace().any(|it| it.starts_with(['/', '#']))
    {
        return None;
    }
    let bare = |it: &str| it.trim_matches(|c: char| !c.is_alphanumeric()).replace('\u{2019}', "'");
    let all: Vec<String> = low.split_whitespace().map(bare).filter(|it| !it.is_empty()).collect();
    let has = |list: &str, word: &str| list.split_whitespace().any(|it| it == word);
    let first = all.first()?;
    let asks = has(ASKS, first);
    let ours = all[1..]
        .iter()
        .any(|it| has(OURS, it) || !asks && has(IS, it) || projects.iter().any(|name| name.to_lowercase() == *it));
    Some(match all.len() {
        _ if has(ORDERS, first) => Sort::Order,
        _ if ours || has(OURS, first) => Sort::Many,
        n if asks && n <= QUESTION => Sort::Question,
        n if !asks && n <= FEW => Sort::Few,
        _ => Sort::Many,
    })
}

impl Leans {
    fn searches(self, sort: Sort) -> bool {
        matches!(sort, Sort::Few | Sort::Question) != (self.0[sort as usize] >= TURNS)
    }

    fn learns(&mut self, sort: Sort, searched: bool) {
        let against = &mut self.0[sort as usize];
        let usual = matches!(sort, Sort::Few | Sort::Question);
        *against = if searched == usual { against.saturating_sub(1) } else { TURNS.min(*against + 1) };
    }
}

impl Desk {
    fn sort_of(&self, words: &str) -> Option<Sort> {
        let projects = self.projects();
        sort(words, &projects.iter().map(|it| it.name).collect::<Vec<_>>())
    }

    /// Whether these words are rather for the web than for an agent.
    pub fn is_search(&self, words: &str) -> bool {
        self.sort_of(words).is_some_and(|it| self.taste.leans.searches(it))
    }

    /// The person took one of the two for these words.
    pub fn searched(&mut self, thing: ThingId, searched: bool) {
        if let Some(sort) = self.sort_of(self.paper(thing).text) {
            self.taste.leans.learns(sort, searched);
            self.stale = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn searches(words: &str) -> bool {
        sort(words, &["Shop"]).is_some_and(|it| Leans::default().searches(it))
    }

    #[test]
    fn a_name_or_a_few_words_are_looked_for_and_an_order_or_our_own_things_are_asked() {
        for words in [
            "Ada Lovelace",
            "weather berlin",
            "rust",
            "what is rust",
            "how tall is the eiffel tower",
            "best espresso machine 2026",
            "Who won the cup?",
        ] {
            assert!(searches(words), "{words}");
        }
        for words in [
            "make it faster",
            "why is the shop slow?",
            "fix the login",
            "how do we round prices?",
            "what is our tax rate",
            "the button lies over the text on a small screen",
            "explain @src/pay.rs",
            "example.test is broken",
            "where is the shop",
            "shop crash",
            "Please help",
            "/plan",
            "hello",
            "two\nlines",
            "",
        ] {
            assert!(!searches(words), "{words}");
        }
    }

    #[test]
    fn two_presses_against_it_turn_one_sort_and_one_press_turns_it_back() {
        let mut it = Leans::default();
        it.learns(Sort::Few, false);
        assert!(it.searches(Sort::Few), "once is no habit");
        it.learns(Sort::Few, false);
        assert!(!it.searches(Sort::Few));
        assert!(it.searches(Sort::Question) && !it.searches(Sort::Order), "the others stay");
        it.learns(Sort::Few, true);
        assert!(it.searches(Sort::Few));
    }
}
