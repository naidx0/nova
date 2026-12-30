//! Count ordered neighbors that reached an input, once per pair and line condition.
//! Never bridge the last press of one play and the first of the next.
use crate::{Result, catalog::Verb, issue, setup, weather::Weather};
use std::{collections::BTreeMap, io::BufRead};

pub fn report(log: impl BufRead, csv: bool) -> Result<()> {
    let labels: Vec<_> = Verb::ALL.iter().map(|v| format!("{v:?}")).collect();
    let number: BTreeMap<_, _> = labels.iter().enumerate().map(|(i, name)| (name.as_str(), i)).collect();
    let n = labels.len();
    let total = n * n;
    let mut counts: BTreeMap<_, _> =
        Weather::ALL.into_iter().map(|(day, _)| (day, vec![(0u64, 0u64); total])).collect();
    for (nline, line) in log.lines().enumerate() {
        let line = line.map_err(setup)?;
        let Some(rest) = line.strip_prefix("tried ") else { continue };
        let mut words = rest.split_whitespace();
        let bad = || issue("input", format!("unrecognised pair record on line {}", nline + 1));
        let rows = counts.get_mut(words.next().ok_or_else(bad)?).ok_or_else(bad)?;
        let mut prev: Option<(usize, bool)> = None;
        for word in words {
            let bare = word.strip_prefix(['!', '?']).unwrap_or(word);
            let i = *number.get(bare).ok_or_else(bad)?;
            let accepted = bare == word;
            if let Some((before, ok)) = prev {
                let count = &mut rows[before * n + i];
                count.0 += 1;
                count.1 += u64::from(accepted && ok);
            }
            prev = Some((i, accepted));
        }
        if prev.is_none() {
            return Err(bad());
        }
    }
    if csv {
        println!("weather,first,second,tried,accepted");
    }
    for (day, _) in Weather::ALL {
        let counts = &counts[day];
        if csv {
            for (pair, (tried, accepted)) in counts.iter().enumerate() {
                println!("{day},{},{},{tried},{accepted}", labels[pair / n], labels[pair % n]);
            }
        } else {
            let tried = counts.iter().filter(|count| count.0 > 0).count();
            let accepted = counts.iter().filter(|count| count.1 > 0).count();
            let occurrences = counts.iter().map(|count| count.0).sum::<u64>();
            println!("{day} tried={tried}/{total} accepted={accepted}/{total} observations={occurrences}");
        }
    }
    Ok(())
}
