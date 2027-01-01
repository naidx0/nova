//! What a person sees of what was looked up on the web for an answer: how many pages it was, and which. What was done in the
//! turn decides whether an answer has that at all, and the engine writes it down with the end: `Read::stands`.

use crate::words::many;
use nova_model::sources::{Page, Read, host};

/// One line of the list.
pub struct Source<'a> {
    pub address: &'a str,
    /// Its own title, else its address without what stands before the site.
    pub name: &'a str,
    pub site: &'a str,
    /// What Nova knows of it. Nothing: the agent opened it with a tool of its own.
    pub page: Option<&'a Page>,
    /// Those that have the same text, which count with it.
    pub copies: Vec<&'a Page>,
}

fn is_address(what: &str) -> bool {
    what.contains("://")
}

/// All pages, each once: those that Nova read, then those that the agent opened by itself.
pub fn list(read: &Read) -> Vec<Source<'_>> {
    let of_nova = read.sources().into_iter().map(|(page, copies)| {
        let name = if page.title.is_empty() { bare(&page.address) } else { &page.title };
        Source { address: &page.address, name, site: page.host(), page: Some(page), copies }
    });
    let is = |one: &str, other: &str| one.trim_end_matches('/') == other.trim_end_matches('/');
    let there = |it: &&String| read.pages.iter().any(|page| page.no.is_none() && is(&page.address, it));
    let own = read.own.what.iter().filter(|it| is_address(it) && !there(it));
    let own = own.map(|it| Source { address: it, name: bare(it), site: host(it), page: None, copies: vec![] });
    of_nova.chain(own).collect()
}

/// What the agent searched for with a tool of its own.
pub fn searches(read: &Read) -> impl Iterator<Item = &str> {
    read.own.what.iter().map(|it| &**it).filter(|it| !is_address(it))
}

fn searched(all: usize) -> String {
    many(all, "search", "searches")
}

/// "4 pages" under the answer. Where nobody knows a page, "2 searches".
pub fn says(read: &Read) -> String {
    match list(read).len() {
        0 => searched(searches(read).count().max(1)),
        all => many(all, "page", "pages"),
    }
}

/// "2 could not be read, 3 searches": what is no page of the list, in one line. Nothing when there is none of it.
pub fn rest(read: &Read) -> Option<String> {
    let no = Some(read.unread().count()).filter(|it| *it > 0).map(|it| format!("{it} could not be read"));
    let looked = Some(searches(read).count()).filter(|it| *it > 0).map(searched);
    Some([no, looked].into_iter().flatten().collect::<Vec<_>>().join(", ")).filter(|it| !it.is_empty())
}

/// An address without what stands before the site.
pub fn bare(address: &str) -> &str {
    address.split_once("://").map_or(address, |it| it.1)
}

/// "14 May 2026" of "2026-05-14".
pub fn day(written: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let mut parts = written.splitn(3, '-').map(|it| it.parse::<usize>().ok());
    let [year, month, day] = [parts.next()??, parts.next()??, parts.next()??];
    Some(format!("{day} {} {year}", MONTHS.get(month.checked_sub(1)?)?))
}

/// The number of a page as an agent or its program writes it for a link to that page: `1`, or `[1]`.
pub fn number(words: &str) -> Option<&str> {
    let words = words.strip_prefix('[').and_then(|it| it.strip_suffix(']')).unwrap_or(words);
    ((1..=3).contains(&words.len()) && words.bytes().all(|it| it.is_ascii_digit())).then_some(words)
}
