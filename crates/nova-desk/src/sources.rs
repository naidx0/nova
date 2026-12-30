//! What a person sees of what was read on the web: small numbers in an answer, and the line under it.

use crate::words::{encode, many};
use nova_model::sources::{Mark, Page, Read, marks};
use std::{borrow::Cow, collections::BTreeMap};

/// The page that a number in an answer stands for. A copy stands for the page that it has its text from.
fn stands_for(read: Option<&Read>, n: u32) -> (u32, Option<&Page>) {
    let of = |n| read.and_then(|it| it.page(n));
    let page = of(n).map(|it| it.same.and_then(of).unwrap_or(it));
    (page.map_or(n, |it| it.n), page)
}

/// Each once, and the sides as they stand: what one mark names.
fn sides(mark: &Mark, read: Option<&Read>, one: &dyn Fn(u32, Option<&Page>) -> String, and: &str) -> String {
    let side = |all: &Vec<u32>| {
        let mut said: Vec<u32> = vec![];
        let all = all.iter().map(|n| stands_for(read, *n)).filter(|it| {
            let new = !said.contains(&it.0);
            said.extend(new.then_some(it.0));
            new
        });
        all.map(|(n, page)| one(n, page)).collect::<Vec<_>>().join(and)
    };
    mark.sides.iter().map(side).collect::<Vec<_>>().join(" vs ")
}

/// A press on the number of a source leads there.
const SOURCE: &str = "nova:source/";
/// This number leads nowhere, and why stands behind it.
const NO_SOURCE: &str = "nova:did/source/";
/// Of a mark whose page Nova did not see. The agent may have it from elsewhere, or made it up.
pub const UNSEEN: &str = "Not read by Nova";

/// How an agent names its sources (`[s3]`), as `link` writes a number and its page. What could not be read and what Nova never
/// saw has the reason instead, which is empty for all of them while the turn goes on. `read` is asked when there is one:
/// nothing while the turn goes on, then what was read for it.
pub(crate) fn numbers<'a, 'b>(
    text: &'a str,
    read: impl FnOnce() -> Option<Option<&'b Read>>,
    link: impl Fn(u32, Result<&Page, &str>) -> String,
) -> Cow<'a, str> {
    let all = marks(text);
    if all.is_empty() {
        return text.into();
    }
    let read = read();
    let one = |n: u32, page: Option<&Page>| {
        let is = match page {
            _ if read.is_none() => Err(""),
            None => Err(UNSEEN),
            Some(page) => page.no.map_or(Ok(page), |no| Err(no.words())),
        };
        link(n, is)
    };
    let (mut out, mut done) = (String::new(), 0);
    for mark in &all {
        out += &text[done..mark.at.start];
        // It stays with the word before it, at the end of a line too.
        let words = out.trim_end_matches(' ');
        if words.ends_with(|c: char| c.is_alphanumeric() || ".,;:!?)]*_~`\"'\u{201d}\u{2019}%€$".contains(c)) {
            out.truncate(words.len());
            out.push('\u{a0}');
        }
        out += &sides(mark, read.flatten(), &one, " ");
        done = mark.at.end;
    }
    Cow::Owned(out + &text[done..])
}

/// For a window, which knows what a press on it does: `[3](nova:source/3)`.
pub(crate) fn to_press(n: u32, is: Result<&Page, &str>) -> String {
    match is {
        Ok(_) => format!("[{n}]({SOURCE}{n})"),
        Err(why) => format!("[{n}]({NO_SOURCE}{})", encode(why, " ")),
    }
}

/// For a page on a phone, where nothing stands under a pointer.
pub(crate) fn to_read(n: u32, is: Result<&Page, &str>) -> String {
    match is {
        Ok(page) => format!("[\\[{n}\\]]({})", encode(&page.address, "()<> \"")),
        Err("") => format!("\\[{n}\\]"),
        Err(why) => format!("\\[{n}: {}\\]", why.to_lowercase()),
    }
}

/// What a small number in an answer leads to.
pub enum Named {
    Source(u32),
    /// Why not. Empty: nobody knows yet.
    No(String),
}

pub fn named(link: &str) -> Option<Named> {
    if let Some(why) = link.strip_prefix(NO_SOURCE) {
        return Some(Named::No(why.replace("%20", " ")));
    }
    link.strip_prefix(SOURCE)?.parse().ok().map(Named::Source)
}

/// "14 pages read, 2 not", of an answer that names one of them.
pub fn pages_read(read: &Read) -> String {
    let pages = |n| many(n, "page", "pages");
    match read.counts() {
        [0, 0] => format!("{} read before", pages(read.before.len())),
        [0, no] => format!("{} not read", pages(no)),
        [yes, 0] => format!("{} read", pages(yes)),
        [yes, no] => format!("{} read, {no} not", pages(yes)),
    }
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

/// What a page is called: by its own title, else by its address without what stands before it.
pub fn page_called(page: &Page) -> &str {
    if page.title.is_empty() { page.address.split_once("://").map_or(&*page.address, |it| it.1) } else { &page.title }
}

/// "[3] Prices, 2 September 2026: https://town.example/prices"
fn line(n: u32, page: Option<&Page>) -> String {
    let Some(page) = page else { return format!("[{n}] {UNSEEN}") };
    let day = day(&page.dated).map(|it| format!(", {it}")).unwrap_or_default();
    let is = page.no.map_or_else(|| format!("{}{day}", page_called(page)), |no| no.words().into());
    format!("[{n}] {is}: {}", page.address)
}

/// The sources that an answer names, a line for each, for whoever takes it elsewhere.
pub(crate) fn listed(text: &str, read: Option<&Read>) -> String {
    let all: BTreeMap<_, _> = marks(text).iter().flat_map(Mark::all).map(|n| stands_for(read, n)).collect();
    let lines: Vec<_> = all.into_iter().map(|(n, page)| line(n, page)).collect();
    if lines.is_empty() { String::new() } else { format!("\n\n{}", lines.join("\n")) }
}

/// "1 and 3 say the opposite", for each two of them.
pub fn opposites(read: &Read) -> Vec<String> {
    read.against.iter().map(|[a, b]| format!("{a} and {b} say the opposite")).collect()
}

/// All of it in words, where nothing can be drawn.
pub fn in_words(read: &Read) -> String {
    let mut all = opposites(read);
    for (page, copies) in read.sources() {
        all.push(line(page.n, Some(page)));
        all.extend(copies.iter().map(|it| format!("    Same text: {}", it.address)));
    }
    all.extend(read.unread().map(|(it, _)| line(it.n, Some(it))));
    if read.own.many > 0 {
        all.push(format!("{}: {}", looked_up(read), read.own.what.join(", ")));
    }
    all.join("\n")
}

/// What an agent looked up past Nova.
pub fn looked_up(read: &Read) -> String {
    format!(
        "{} by the agent itself. Nova did not see what came of them",
        many(read.own.many as usize, "lookup", "lookups")
    )
}

/// The words for whoever takes them elsewhere: the numbers alone.
pub(crate) fn copied(text: &str, read: Option<&Read>) -> String {
    let (mut out, mut done) = (String::new(), 0);
    for mark in marks(text) {
        out += &format!("{}[{}]", &text[done..mark.at.start], sides(&mark, read, &|n, _| n.to_string(), ", "));
        done = mark.at.end;
    }
    out + &text[done..]
}
