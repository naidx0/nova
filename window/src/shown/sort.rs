//! A table one can put in order: a press on the head of a column, once more the other way round, and a third time as it was
//! written. It stays so while more rows come and when one comes back to it.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use stencil_ui::{Document, Event, EventKind, Key, NodeId};

/// Fewer rows are in order at a glance.
const ROWS: usize = 3;

/// The tables that are in another order than they were written, by the words of their head and first row: the column, and
/// whether its largest is on top.
#[derive(Default)]
struct Sorted(HashMap<u64, (usize, bool)>);

/// A table as it was written.
#[derive(Clone)]
struct Table {
    key: u64,
    heads: Vec<NodeId>,
    rows: Vec<NodeId>,
}

/// Looks over a table that was drawn anew.
pub fn table(doc: &mut Document, at: NodeId) {
    let all = |doc: &Document, what| doc.query_all_in(at, what).unwrap_or_default();
    let mut rows = all(doc, "tbody.md-rec");
    if rows.is_empty() {
        rows = all(doc, "tbody > tr");
    }
    if rows.len() < ROWS {
        return;
    }
    let had = doc.state::<Table>(at).filter(|it| it.rows.first().is_some_and(|row| doc.is_attached(*row))).cloned();
    if let Some(had) = had {
        // More rows can have come at its end. In another order they say nothing of how they were written.
        if had.rows != rows && !is_sorted(doc, at) {
            doc.set_state(at, Table { rows, ..had });
        }
        return;
    }
    let heads = all(doc, "thead th");
    let mut key = DefaultHasher::new();
    heads.iter().chain(&rows[..1]).for_each(|it| doc.text_content(*it).hash(&mut key));
    for (n, head) in heads.iter().copied().enumerate() {
        doc.add_class(head, "sorts");
        doc.set_attr(head, "tabindex", "0");
        doc.on_event(head, EventKind::Click, move |doc, _| press(doc, at, n));
        doc.on_event(head, EventKind::KeyDown, move |doc, ev: &mut Event| {
            if matches!(ev.key, Some(Key::Enter | Key::Space)) {
                ev.prevent();
                press(doc, at, n);
            }
        });
    }
    doc.set_state(at, Table { key: key.finish(), heads, rows });
    order(doc, at);
}

/// Whether it stands in another order than it was written.
pub fn is_sorted(doc: &Document, at: NodeId) -> bool {
    doc.query_all_in(at, "th:is([aria-sort='ascending'], [aria-sort='descending'])").is_ok_and(|it| !it.is_empty())
}

fn press(doc: &mut Document, at: NodeId, n: usize) {
    let Some(table) = doc.state::<Table>(at).cloned() else { return };
    let root = doc.root();
    let mut all = doc.state_mut::<Sorted>(root).map(std::mem::take).unwrap_or_default();
    // Of numbers one wants the largest first, of days the earliest and of words the first letter.
    let first = table.rows.iter().any(|row| {
        let cell = cell(doc, *row, n);
        day(&cell).is_none() && amount(&cell).is_some()
    });
    match all.0.get(&table.key).copied() {
        Some((it, down)) if it == n && down != first => all.0.remove(&table.key),
        Some((it, down)) if it == n => all.0.insert(table.key, (n, !down)),
        _ => all.0.insert(table.key, (n, first)),
    };
    doc.set_state(root, all);
    order(doc, at);
}

fn cell(doc: &Document, row: NodeId, n: usize) -> String {
    let cells = doc.query_all_in(row, "td").unwrap_or_default();
    cells.get(n).map_or(String::new(), |it| doc.text_content(*it).trim().to_owned())
}

fn order(doc: &mut Document, at: NodeId) {
    let Some(table) = doc.state::<Table>(at).cloned() else { return };
    let by = doc.state::<Sorted>(doc.root()).and_then(|it| it.0.get(&table.key)).copied();
    let mut rows: Vec<_> =
        table.rows.iter().map(|it| (*it, by.map_or(String::new(), |(n, _)| cell(doc, *it, n)))).collect();
    if let Some((_, down)) = by {
        // What is not there stands last, whichever way.
        rows.sort_by(|(_, a), (_, b)| {
            none(a).cmp(&none(b)).then_with(|| {
                if none(a) {
                    Ordering::Equal
                } else if down {
                    compare(b, a)
                } else {
                    compare(a, b)
                }
            })
        });
    }
    for (n, head) in table.heads.iter().enumerate() {
        let way = by.filter(|it| it.0 == n).map(|it| if it.1 { "descending" } else { "ascending" });
        doc.set_attr(*head, "aria-sort", way.unwrap_or("none"));
    }
    if let Some(parent) = rows.first().and_then(|it| doc.parent(it.0)) {
        rows.iter().for_each(|it| doc.append(parent, it.0));
    }
}

fn none(cell: &str) -> bool {
    !cell.contains(char::is_alphanumeric)
}

fn compare(a: &str, b: &str) -> Ordering {
    let weighs = |it| day(it).or_else(|| amount(it));
    match (weighs(a), weighs(b)) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        _ => a.to_lowercase().cmp(&b.to_lowercase()),
    }
}

/// How much of one thing each unit is. Of units that are not here one column has only one.
const UNITS: [(&str, f64); 22] = [
    ("k", 1e3),
    ("M", 1e6),
    ("million", 1e6),
    ("bn", 1e9),
    ("B", 1e9),
    ("KB", 1e3),
    ("kB", 1e3),
    ("MB", 1e6),
    ("GB", 1e9),
    ("TB", 1e12),
    ("KiB", 1e3),
    ("MiB", 1e6),
    ("GiB", 1e9),
    ("ms", 1e-3),
    ("min", 60.0),
    ("m", 60.0),
    ("h", 3600.0),
    ("hours", 3600.0),
    ("d", 86400.0),
    ("days", 86400.0),
    ("weeks", 604800.0),
    ("months", 2.6e6),
];
const DAYS: &str = "january february march april may june july august september october november december monday tuesday wednesday thursday friday saturday sunday";

/// Where a day stands among others: "24 December 2026", "Dec 24", or only "Monday".
fn day(cell: &str) -> Option<f64> {
    let named = |word: &str| {
        DAYS.split(' ').position(|it| {
            if word.len() == 3 { it.starts_with(&word.to_lowercase()) } else { it == word.to_lowercase() }
        })
    };
    let words = || cell.split([' ', ',', '.']).filter(|it| !it.is_empty());
    let at = words().find_map(named)?;
    let numbers =
        words().filter(|it| named(it).is_none()).map(|it| it.parse::<f64>().ok()).collect::<Option<Vec<_>>>()?;
    Some(numbers.into_iter().map(|it| if it > 31.0 { it * 500.0 } else { it }).sum::<f64>() + at as f64 * 32.0)
}

/// What a cell with a number is worth beside others, with its unit.
fn amount(cell: &str) -> Option<f64> {
    let cell = cell.trim_start_matches(|c: char| "~<>\u{2248}$\u{20ac}\u{a3}+ ".contains(c));
    let (sign, cell) = cell.strip_prefix(['-', '\u{2212}']).map_or((1.0, cell), |it| (-1.0, it));
    let cell = cell.trim_start_matches(|c: char| "$\u{20ac}\u{a3}".contains(c));
    let end = cell.find(|c: char| !c.is_ascii_digit() && !",. ".contains(c)).unwrap_or(cell.len());
    let (digits, unit) = (cell[..end].trim().replace(' ', ""), cell[end..].trim());
    // "1,250" is a thousand and more, "12,5" is not.
    let thousands = digits.split(',').skip(1).all(|it| it.split('.').next().is_some_and(|it| it.len() == 3));
    let digits = if thousands { digits.replace(',', "") } else { digits.replace('.', "").replace(',', ".") };
    // A date in figures and the like are words, and stand right as such.
    let known = UNITS.iter().find(|it| it.0 == unit).map(|it| it.1);
    let other = unit.chars().all(|c| c.is_alphabetic() || "%\u{20ac}$/ ".contains(c));
    Some(sign * digits.parse::<f64>().ok()? * known.or(other.then_some(1.0))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As a person would put them, whatever stands around the numbers.
    #[test]
    fn a_column_goes_in_the_order_a_person_means() {
        for all in [
            "-3|0|2|10|1,250|12,000.5",
            "$9|$10.50|$1,200",
            "9 \u{20ac}|12,5 \u{20ac}|80 \u{20ac}",
            "3%|12%|100%",
            "900 ms|1.5 s|2 min|1 h|3 days",
            "800 KB|1.2 MB|3 GB",
            "950|12k|1.2M",
            "24 Nov|3 Dec|24 Dec",
            "Dec 30, 2025|Jan 2, 2026",
            "Monday|Tuesday|Sunday",
            "2025-12-31|2026-01-02",
            "apple|Banana|cherry",
            "Decimal|Marble|Monitor",
            "~5|about seven",
        ] {
            let right: Vec<_> = all.split('|').collect();
            let mut now = right.clone();
            now.reverse();
            now.sort_by(|a, b| compare(a, b));
            assert_eq!(now, right);
        }
    }
}
