//! What a tile of the slim list says instead of a name: one or two letters, no two alike as far as that can be had.

use std::collections::{HashMap, HashSet};

use nova_model::ThingId;

/// Those that say nothing about a name.
const SMALL: &[&str] = &["a", "an", "the", "of", "for", "to", "in", "on", "and", "with"];

/// What could stand for this name, the best first.
fn ways(name: &str) -> Vec<String> {
    let words: Vec<Vec<char>> =
        name.split(|c: char| !c.is_alphanumeric()).filter(|it| !it.is_empty()).map(|it| it.chars().collect()).collect();
    let Some((one, more)) = words.split_first() else {
        return name.trim().chars().next().map(String::from).into_iter().collect();
    };
    // A sign for a whole word says enough alone, and two are too wide.
    if one[0] as u32 >= 0x2E80 {
        return words.iter().flatten().map(|c| c.to_string()).collect();
    }
    let with = |c: &char| one[0].to_uppercase().chain([*c]).collect::<String>();
    let says = |word: &&Vec<char>| !SMALL.contains(&&*word.iter().collect::<String>().to_lowercase());
    let mut all = vec![];
    if let [two] = more {
        all.push(with(&two[0]));
    }
    all.push(one.get(1).map_or_else(|| one[0].to_uppercase().collect(), with));
    all.extend(more.iter().filter(says).map(|it| with(&it[0])));
    all.extend(one.iter().skip(2).chain(more.iter().flatten()).map(with));
    all
}

/// The letters of each. They come oldest first, so what is new takes what is left, and what has its letters keeps them
/// while they still are of its name.
pub(crate) fn of<'a>(
    names: impl Iterator<Item = (ThingId, &'a str)>,
    had: &HashMap<ThingId, String>,
) -> HashMap<ThingId, String> {
    let (mut taken, mut left, mut all) = (HashSet::new(), vec![], HashMap::new());
    for (id, name) in names {
        let ways = ways(name);
        match had.get(&id).filter(|it| ways.contains(it) && !taken.contains(*it)) {
            Some(it) => {
                taken.insert(it.clone());
                all.insert(id, it.clone());
            }
            None => left.push((id, ways)),
        }
    }
    for (id, ways) in left {
        let it = ways.iter().find(|it| !taken.contains(*it)).or(ways.first()).cloned().unwrap_or_default();
        taken.insert(it.clone());
        all.insert(id, it);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(names: &[&str]) -> Vec<String> {
        let ids: Vec<_> = names.iter().map(|_| ThingId::new()).collect();
        let all = of(ids.iter().copied().zip(names.iter().copied()), &HashMap::new());
        ids.iter().map(|id| all[id].clone()).collect()
    }

    #[test]
    fn two_that_begin_alike_have_other_letters() {
        assert_eq!(says(&["Fix the till", "Fix the address", "Launch page", "tea"]), ["Fi", "Fa", "Lp", "Te"]);
        let many = says(&["Session 1", "Session 2", "Session 3", "Session 4"]);
        assert_eq!(many, ["S1", "S2", "S3", "S4"]);
        assert_eq!(says(&["x", "顧客への手紙", "", "Order", "Order"])[..2], ["X", "顧"]);
    }

    /// Whoever learned that Fa is the address does not look for it again because something else was settled.
    #[test]
    fn what_has_its_letters_keeps_them_until_it_has_another_name() {
        let (till, address) = (ThingId::new(), ThingId::new());
        let first = of([(till, "Fix the till"), (address, "Fix the address")].into_iter(), &HashMap::new());
        let then = of([(address, "Fix the address")].into_iter(), &first);
        assert_eq!(then[&address], "Fa");
        let named = of([(address, "Letters")].into_iter(), &then);
        assert_eq!(named[&address], "Le");
    }
}
